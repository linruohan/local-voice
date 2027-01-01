use std::cell::RefCell;

use anyhow::{Context, Result};

use crate::abi::{Recognizer, SpeakerExtractor};
use crate::chunker;
use crate::dsp::{Params, Scratch as DspScratch};

use super::padded_for_asr_into;

/// Buffers reused across transcription calls on the recognition thread.
#[derive(Default)]
pub(crate) struct TranscribeScratch {
    dsp: DspScratch,
    padded: Vec<f32>,
    pieces: Vec<String>,
}

/// The recognition-side pieces of an `Engine` (everything except the VAD).
/// They can be moved to a dedicated transcription thread while the VAD stays
/// with the audio thread, so inference never blocks audio consumption.
pub struct RecognitionParts {
    pub recognizer: Option<Recognizer>,
    pub extractor: Option<SpeakerExtractor>,
    /// Sound processing before recognition: 80 Hz high-pass, one gain from
    /// the speech, and the limiter ([`crate::dsp::process_file`]).
    pub clean: bool,
    pub(crate) scratch: RefCell<TranscribeScratch>,
}

impl RecognitionParts {
    pub fn transcribe_buffer(&self, samples: &[f32], sample_rate: u32) -> Result<String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        let recognizer = self
            .recognizer
            .as_ref()
            .context("final ASR model is not loaded")?;
        let mut guard = self.scratch.borrow_mut();
        let scratch = &mut *guard;
        if self.clean {
            crate::dsp::process_file_with_scratch(
                samples,
                sample_rate,
                &Params::default(),
                &mut scratch.dsp,
            );
        }
        let samples: &[f32] = if self.clean {
            scratch.dsp.cleaned()
        } else {
            samples
        };
        let input = padded_for_asr_into(samples, sample_rate, &mut scratch.padded);
        scratch.pieces.clear();
        for span in chunker::split(&input, sample_rate as usize) {
            let window = &input[span.start..span.end];
            let result = recognizer.transcribe(window, sample_rate as i32)?;
            let cleaned = chunker::clean_text(&result.text);
            if !cleaned.is_empty() {
                scratch.pieces.push(cleaned);
            }
        }
        Ok(chunker::join_pieces(&scratch.pieces))
    }
}
