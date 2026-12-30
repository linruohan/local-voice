use anyhow::{bail, Result};

use crate::chunker;
use crate::gate::{self, GateThresholds, Voiceprint};

use super::cleaned_for_asr;
use super::clip::Clip;
use super::engine::Engine;
use super::{Report, SHORT_UTTERANCE_SECONDS};

impl Engine {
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

        // Sound processing before the voice activity detection and the
        // recognizer: high-pass, one gain from the speech, the limiter. The
        // voiceprint gate keeps the raw audio.
        let cleaned = cleaned_for_asr(samples, sample_rate, self.clean);
        let asr: &[f32] = cleaned.as_deref().unwrap_or(samples);

        let mut pieces: Vec<String> = Vec::new();
        let split_with_vad = use_vad && self.vad.is_some() && duration >= SHORT_UTTERANCE_SECONDS;

        if split_with_vad {
            let Some(vad) = self.vad.as_ref() else {
                bail!("VAD 未加载");
            };
            vad.reset();
            let speech = gate::merge_short_neighbors(gate::extract_speech(vad, asr), sample_rate);
            for clip in speech {
                let clip_seconds = clip.samples.len() as f32 / sample_rate as f32;
                let start = clip.start.max(0) as f32 / sample_rate as f32;
                let gate_samples = super::raw_under(samples, clip.start, clip.samples.len())
                    .unwrap_or(&clip.samples);
                self.recognize_clip(
                    &Clip {
                        samples: &clip.samples,
                        gate: gate_samples,
                        start,
                        end: start + clip_seconds,
                    },
                    sample_rate,
                    voiceprint,
                    thresholds,
                    &mut report,
                    &mut pieces,
                )?;
            }
        } else {
            self.recognize_clip(
                &Clip {
                    samples: asr,
                    gate: samples,
                    start: 0.0,
                    end: duration,
                },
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
}
