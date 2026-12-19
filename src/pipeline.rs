use std::sync::Arc;

use anyhow::Result;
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
    recognizer: Recognizer,
    vad: Option<Vad>,
    extractor: Option<SpeakerExtractor>,
}

pub struct EngineOptions<'a> {
    pub lib_dir: Option<&'a std::path::Path>,
    pub store: &'a Store,
    pub language: Option<&'a str>,
    pub threads: i32,
    pub need_vad: bool,
    pub need_speaker: bool,
}

impl Engine {
    pub fn new(options: EngineOptions<'_>) -> Result<Self> {
        let lib_dir = crate::abi::resolve_lib_dir(options.lib_dir)?;
        let sherpa = Arc::new(Sherpa::load(&lib_dir)?);

        let model = options.store.require(Role::AsrModel)?;
        let tokens = options.store.require(Role::AsrTokens)?;
        let recognizer =
            Recognizer::new(&sherpa, &model, &tokens, options.language, options.threads)?;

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
        let speech = if use_vad {
            match &self.vad {
                Some(vad) => {
                    vad.reset();
                    gate::extract_speech(vad, samples)
                }
                None => vec![samples.to_vec()],
            }
        } else {
            vec![samples.to_vec()]
        };

        let mut offset = 0.0f32;

        for clip in speech {
            let clip_seconds = clip.len() as f32 / sample_rate as f32;
            let start = offset;
            let end = offset + clip_seconds;
            offset = end;

            let mut score = None;
            let mut rejected = false;

            if let (Some(print), Some(extractor)) = (voiceprint, &self.extractor) {
                if let Some(embedding) = extractor.embed(&clip) {
                    let value = print.score(&embedding);
                    score = Some(value);
                    if value < thresholds.threshold {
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
                continue;
            }

            let mut text_pieces = Vec::new();
            let mut lang = None;

            for span in chunker::split(&clip, sample_rate as usize) {
                let window = &clip[span.start..span.end];
                let result = self.recognizer.transcribe(window, sample_rate as i32)?;
                let cleaned = chunker::clean_text(&result.text);
                if lang.is_none() {
                    lang = result.lang.clone();
                }
                if !cleaned.is_empty() {
                    text_pieces.push(cleaned);
                }
            }

            let text = chunker::join_pieces(&text_pieces);
            if !text.is_empty() {
                pieces.push(text.clone());
            }

            report.segments.push(SegmentReport {
                start,
                end,
                text,
                lang,
                speaker_score: score,
                rejected: false,
            });
        }

        report.text = chunker::join_pieces(&pieces);
        Ok(report)
    }

    pub fn transcribe_span(&self, samples: &[f32], sample_rate: u32, span: Span) -> Result<String> {
        let window = &samples[span.start.min(samples.len())..span.end.min(samples.len())];
        let result = self.recognizer.transcribe(window, sample_rate as i32)?;
        Ok(chunker::clean_text(&result.text))
    }

    pub fn vad(&self) -> Option<&Vad> {
        self.vad.as_ref()
    }

    pub fn extractor(&self) -> Option<&SpeakerExtractor> {
        self.extractor.as_ref()
    }
}

pub fn default_threads() -> i32 {
    let count = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(2);
    count.clamp(1, 4) as i32
}

impl Engine {
    pub fn transcribe_buffer(&self, samples: &[f32], sample_rate: u32) -> Result<String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        let mut pieces = Vec::new();
        for span in chunker::split(samples, sample_rate as usize) {
            let window = &samples[span.start..span.end];
            let result = self.recognizer.transcribe(window, sample_rate as i32)?;
            let cleaned = chunker::clean_text(&result.text);
            if !cleaned.is_empty() {
                pieces.push(cleaned);
            }
        }
        Ok(chunker::join_pieces(&pieces))
    }
}
