use anyhow::{Context, Result};

use crate::chunker;
use crate::gate::{self, GateThresholds, Voiceprint};

use super::engine::Engine;
use super::{padded_for_asr, Report, SegmentReport};

/// One speech clip: the audio to transcribe and the raw audio under it that
/// the voiceprint gate scores.
pub(in crate::pipeline) struct Clip<'a> {
    pub samples: &'a [f32],
    pub gate: &'a [f32],
    pub start: f32,
    pub end: f32,
}

impl Engine {
    pub(in crate::pipeline) fn recognize_clip(
        &self,
        clip: &Clip<'_>,
        sample_rate: u32,
        voiceprint: Option<&Voiceprint>,
        thresholds: GateThresholds,
        report: &mut Report,
        pieces: &mut Vec<String>,
    ) -> Result<()> {
        let Clip {
            samples,
            gate,
            start,
            end,
        } = *clip;
        let clip_seconds = (end - start).max(0.0);
        let mut score = None;
        let mut rejected = false;

        if let (Some(print), Some(extractor)) = (voiceprint, &self.extractor) {
            if let Some(embedding) = extractor.embed(gate) {
                let value = print.score(&embedding);
                score = Some(value);
                if value < thresholds.threshold && gate::enough_speech_for_gate(gate, sample_rate) {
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
                .context("final ASR model is not loaded")?;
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
}
