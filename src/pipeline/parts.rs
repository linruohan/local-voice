use anyhow::{Context, Result};

use crate::abi::{Recognizer, SpeakerExtractor};
use crate::chunker;

use super::padded_for_asr;

/// The recognition-side pieces of an `Engine` (everything except the VAD).
/// They can be moved to a dedicated transcription thread while the VAD stays
/// with the audio thread, so inference never blocks audio consumption.
pub struct RecognitionParts {
    pub recognizer: Option<Recognizer>,
    pub extractor: Option<SpeakerExtractor>,
    /// Sound processing before recognition: 80 Hz high-pass, one gain from
    /// the speech, and the limiter ([`crate::dsp::process_file`]).
    pub clean: bool,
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
        let cleaned = if self.clean {
            Some(crate::dsp::process_file(samples, sample_rate, &Default::default()).0)
        } else {
            None
        };
        let samples: &[f32] = cleaned.as_deref().unwrap_or(samples);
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
