use std::borrow::Cow;
use std::sync::Arc;

use anyhow::{Context, Result};
use serde::Serialize;

use crate::abi::{Recognizer, Sherpa, SpeakerExtractor, Vad, VadParams};
use crate::chunker::{self, Span};
use crate::gate::{self, GateThresholds, Voiceprint};
use crate::models::{Role, Store};

pub const VAD_THRESHOLD: f32 = 0.5;
pub const VAD_MIN_SILENCE: f32 = 0.25;
pub const VAD_MIN_SPEECH: f32 = 0.25;
pub const VAD_MAX_SPEECH: f32 = 20.0;
pub const VAD_WINDOW_SIZE: i32 = 512;
pub const VAD_BUFFER_SECONDS: f32 = 30.0;

/// Single-word clips come out of the VAD trimmed too tight and the ASR
/// mis-recognizes them ("hi" -> "はい" etc.). A little silence on both sides,
/// as in natural speech, restores accuracy; longer clips are left untouched.
pub const SHORT_CLIP_SECONDS: f32 = 1.0;
pub const PAD_LEAD_SECONDS: f32 = 0.2;
pub const PAD_TRAIL_SECONDS: f32 = 0.5;

/// Captures shorter than this are a single short utterance ("hello", "hi").
/// They are transcribed whole, with their natural pauses, instead of being
/// cut into tight VAD fragments that the ASR mis-recognizes.
pub const SHORT_UTTERANCE_SECONDS: f32 = 4.0;

/// Pad a short clip with silence for the ASR. Long clips are borrowed back
/// without copying, so the hot path pays nothing.
pub fn padded_for_asr(samples: &[f32], sample_rate: u32) -> Cow<'_, [f32]> {
    let seconds = samples.len() as f32 / sample_rate.max(1) as f32;
    if samples.is_empty() || seconds >= SHORT_CLIP_SECONDS {
        return Cow::Borrowed(samples);
    }
    let lead = (PAD_LEAD_SECONDS * sample_rate as f32) as usize;
    let trail = (PAD_TRAIL_SECONDS * sample_rate as f32) as usize;
    let mut out = vec![0.0f32; lead + samples.len() + trail];
    out[lead..lead + samples.len()].copy_from_slice(samples);
    Cow::Owned(out)
}

/// The VAD tuning used across the app, as one bundle for `Vad::new`.
pub const VAD_PARAMS: VadParams = VadParams {
    threshold: VAD_THRESHOLD,
    min_silence: VAD_MIN_SILENCE,
    min_speech: VAD_MIN_SPEECH,
    max_speech: VAD_MAX_SPEECH,
    window_size: VAD_WINDOW_SIZE,
    buffer_seconds: VAD_BUFFER_SECONDS,
};

#[derive(Debug, Clone, Serialize)]
pub struct SegmentReport {
    pub start: f32,
    pub end: f32,
    pub text: String,
    pub lang: Option<String>,
    pub speaker_score: Option<f32>,
    pub rejected: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub text: String,
    pub duration: f32,
    pub segments: Vec<SegmentReport>,
    pub rejected_seconds: f32,
}

pub struct Engine {
    sherpa: Arc<Sherpa>,
    recognizer: Option<Recognizer>,
    vad: Option<Vad>,
    extractor: Option<SpeakerExtractor>,
}

/// The recognition-side pieces of an `Engine` (everything except the VAD).
/// They can be moved to a dedicated transcription thread while the VAD stays
/// with the audio thread, so inference never blocks audio consumption.
pub struct RecognitionParts {
    pub recognizer: Option<Recognizer>,
    pub extractor: Option<SpeakerExtractor>,
}

impl RecognitionParts {
    pub fn transcribe_buffer(&self, samples: &[f32], sample_rate: u32) -> Result<String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        let recognizer = self
            .recognizer
            .as_ref()
            .context("SenseVoice is not loaded")?;
        let input = padded_for_asr(samples, sample_rate);
        let mut pieces = Vec::new();
        for span in chunker::split(&input, sample_rate as usize) {
            let window = &input[span.start..span.end];
            let result = recognizer.transcribe(window, sample_rate as i32)?;
            let cleaned = chunker::clean_text(&result.text);
            if !cleaned.is_empty() {
                pieces.push(cleaned);
            }
        }
        Ok(chunker::join_pieces(&pieces))
    }
}

pub struct EngineOptions<'a> {
    pub lib_dir: Option<&'a std::path::Path>,
    pub store: &'a Store,
    pub language: Option<&'a str>,
    pub threads: i32,
    pub need_vad: bool,
    pub need_speaker: bool,
    /// File transcription needs SenseVoice. Live dictation can skip it when
    /// the streaming model is already doing the recognition.
    pub need_asr: bool,
}

impl Engine {
    pub fn new(options: EngineOptions<'_>) -> Result<Self> {
        let lib_dir = crate::abi::resolve_lib_dir(options.lib_dir)?;
        let sherpa = Sherpa::shared(&lib_dir)?;

        let recognizer = if options.need_asr {
            let model = options.store.require(Role::AsrModel)?;
            let tokens = options.store.require(Role::AsrTokens)?;
            Some(Recognizer::new(
                &sherpa,
                &model,
                &tokens,
                options.language,
                options.threads,
            )?)
        } else {
            None
        };

        let vad = if options.need_vad || options.need_speaker {
            let path = options.store.require(Role::Vad)?;
            Some(Vad::new(&sherpa, &path, VAD_PARAMS)?)
        } else {
            None
        };

        let extractor = if options.need_speaker {
            let path = options.store.require(Role::Speaker)?;
            Some(SpeakerExtractor::new(&sherpa, &path)?)
        } else {
            None
        };

        Ok(Self {
            sherpa,
            recognizer,
            vad,
            extractor,
        })
    }

    pub fn sherpa(&self) -> &Arc<Sherpa> {
        &self.sherpa
    }

    pub fn transcribe(
        &mut self,
        samples: &[f32],
        sample_rate: u32,
        use_vad: bool,
        voiceprint: Option<&Voiceprint>,
        thresholds: GateThresholds,
    ) -> Result<Report> {
        let duration = samples.len() as f32 / sample_rate as f32;
        let mut report = Report {
            text: String::new(),
            duration,
            segments: Vec::new(),
            rejected_seconds: 0.0,
        };

        if samples.is_empty() {
            return Ok(report);
        }

        let mut pieces: Vec<String> = Vec::new();
        let split_with_vad = use_vad && self.vad.is_some() && duration >= SHORT_UTTERANCE_SECONDS;

        if split_with_vad {
            let vad = self.vad.as_ref().expect("vad present");
            vad.reset();
            let speech =
                gate::merge_short_neighbors(gate::extract_speech(vad, samples), sample_rate);
            for clip in speech {
                let clip_seconds = clip.samples.len() as f32 / sample_rate as f32;
                let start = clip.start.max(0) as f32 / sample_rate as f32;
                self.recognize_clip(
                    &clip.samples,
                    start,
                    start + clip_seconds,
                    sample_rate,
                    voiceprint,
                    thresholds,
                    &mut report,
                    &mut pieces,
                )?;
            }
        } else {
            self.recognize_clip(
                samples,
                0.0,
                duration,
                sample_rate,
                voiceprint,
                thresholds,
                &mut report,
                &mut pieces,
            )?;
        }

        report.text = chunker::join_pieces(&pieces);
        Ok(report)
    }

    fn recognize_clip(
        &self,
        samples: &[f32],
        start: f32,
        end: f32,
        sample_rate: u32,
        voiceprint: Option<&Voiceprint>,
        thresholds: GateThresholds,
        report: &mut Report,
        pieces: &mut Vec<String>,
    ) -> Result<()> {
        let clip_seconds = (end - start).max(0.0);
        let mut score = None;
        let mut rejected = false;

        if let (Some(print), Some(extractor)) = (voiceprint, &self.extractor) {
            if let Some(embedding) = extractor.embed(samples) {
                let value = print.score(&embedding);
                score = Some(value);
                if value < thresholds.threshold
                    && gate::enough_speech_for_gate(samples, sample_rate)
                {
                    rejected = true;
                }
            }
        }

        if rejected {
            report.rejected_seconds += clip_seconds;
            report.segments.push(SegmentReport {
                start,
                end,
                text: String::new(),
                lang: None,
                speaker_score: score,
                rejected: true,
            });
            return Ok(());
        }

        let mut text_pieces = Vec::new();
        let mut lang = None;

        let input = padded_for_asr(samples, sample_rate);
        for span in chunker::split(&input, sample_rate as usize) {
            let window = &input[span.start..span.end];
            let recognizer = self
                .recognizer
                .as_ref()
                .context("SenseVoice is not loaded")?;
            let result = recognizer.transcribe(window, sample_rate as i32)?;
            let cleaned = chunker::clean_text(&result.text);
            if lang.is_none() {
                lang = result.lang.clone();
            }
            if !cleaned.is_empty() {
                text_pieces.push(cleaned);
            }
        }

        let text = chunker::join_pieces(&text_pieces);
        report.segments.push(SegmentReport {
            start,
            end,
            text: text.clone(),
            lang,
            speaker_score: score,
            rejected: false,
        });
        if !text.is_empty() {
            pieces.push(text);
        }
        Ok(())
    }

    pub fn transcribe_span(&self, samples: &[f32], sample_rate: u32, span: Span) -> Result<String> {
        let window = &samples[span.start.min(samples.len())..span.end.min(samples.len())];
        let recognizer = self
            .recognizer
            .as_ref()
            .context("SenseVoice is not loaded")?;
        let result = recognizer.transcribe(window, sample_rate as i32)?;
        Ok(chunker::clean_text(&result.text))
    }

    pub fn vad(&self) -> Option<&Vad> {
        self.vad.as_ref()
    }

    pub fn extractor(&self) -> Option<&SpeakerExtractor> {
        self.extractor.as_ref()
    }

    /// Runtime version string, surfaced to the UI without a second DLL load.
    pub fn sherpa_version(&self) -> Option<String> {
        Some(self.sherpa.version())
    }

    /// Split the engine: recognition parts move to the transcription thread,
    /// the VAD stays with the audio-consumption thread.
    pub fn into_parts(self) -> (RecognitionParts, Option<Vad>) {
        (
            RecognitionParts {
                recognizer: self.recognizer,
                extractor: self.extractor,
            },
            self.vad,
        )
    }
}
pub fn default_threads() -> i32 {
    let count = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(2);
    count.clamp(1, 4) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_clips_are_padded_for_asr() {
        let clip = vec![0.5f32; 8_000]; // 0.5s at 16 kHz
        let padded = padded_for_asr(&clip, 16_000);
        assert_eq!(padded.len(), 8_000 + 3_200 + 8_000);
        assert!(padded[..3_200].iter().all(|value| *value == 0.0));
        assert_eq!(&padded[3_200..11_200], &clip[..]);
        let long = vec![0.5f32; 32_000];
        assert!(matches!(padded_for_asr(&long, 16_000), Cow::Borrowed(_)));
    }
}
