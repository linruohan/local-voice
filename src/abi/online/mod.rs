use std::ffi::{c_void, CString};
use std::path::Path;
use std::ptr;
use std::sync::Arc;

use anyhow::{bail, Result};

use super::*;

/// Streaming Zipformer transducer (X-ASR). One recognizer can create many
/// streams; dictation keeps a single stream and resets it between utterances.
pub struct OnlineRecognizer {
    pub(super) sherpa: Arc<Sherpa>,
    pub(super) ptr: *const c_void,
    pub(super) hotwords_enabled: bool,
}

unsafe impl Send for OnlineRecognizer {}

/// The four files an X-ASR streaming transducer needs.
#[derive(Clone, Copy)]
pub struct OnlineModel<'a> {
    pub encoder: &'a Path,
    pub decoder: &'a Path,
    pub joiner: &'a Path,
    pub tokens: &'a Path,
}

impl OnlineRecognizer {
    pub fn new(sherpa: &Arc<Sherpa>, model: &OnlineModel<'_>, num_threads: i32) -> Result<Self> {
        Self::with_hotwords(sherpa, model, num_threads, None, 1.5)
    }

    /// `bpe_vocab` enables hotword decoding (modified beam search with
    /// `hotword_score`); without it the recognizer runs greedy search.
    pub fn with_hotwords(
        sherpa: &Arc<Sherpa>,
        model: &OnlineModel<'_>,
        num_threads: i32,
        bpe_vocab: Option<&Path>,
        hotword_score: f32,
    ) -> Result<Self> {
        let OnlineModel {
            encoder,
            decoder,
            joiner,
            tokens,
        } = *model;
        let encoder_c = cstring_path(encoder)?;
        let decoder_c = cstring_path(decoder)?;
        let joiner_c = cstring_path(joiner)?;
        let tokens_c = cstring_path(tokens)?;
        let provider_c = CString::new("cpu")?;
        let greedy_c = CString::new("greedy_search")?;
        let beam_c = CString::new("modified_beam_search")?;
        let modeling_c = CString::new("bpe")?;
        let vocab_c = match bpe_vocab {
            Some(path) => Some(cstring_path(path)?),
            None => None,
        };
        let hotwords_enabled = vocab_c.is_some();

        let mut config = OnlineRecognizerConfig::zeroed();
        config.feat(SAMPLE_RATE, FEATURE_DIM);
        config.set_ptr(ONLINE_ENCODER_OFFSET, encoder_c.as_ptr());
        config.set_ptr(ONLINE_DECODER_OFFSET, decoder_c.as_ptr());
        config.set_ptr(ONLINE_JOINER_OFFSET, joiner_c.as_ptr());
        config.set_ptr(ONLINE_TOKENS_OFFSET, tokens_c.as_ptr());
        config.set_i32(ONLINE_NUM_THREADS_OFFSET, num_threads.max(1));
        config.set_i32(ONLINE_DEBUG_OFFSET, 0);
        config.set_ptr(ONLINE_PROVIDER_OFFSET, provider_c.as_ptr());
        if let Some(vocab) = &vocab_c {
            config.set_ptr(ONLINE_MODELING_UNIT_OFFSET, modeling_c.as_ptr());
            config.set_ptr(ONLINE_BPE_VOCAB_OFFSET, vocab.as_ptr());
            config.set_ptr(ONLINE_DECODING_OFFSET, beam_c.as_ptr());
            config.set_i32(ONLINE_MAX_ACTIVE_PATHS_OFFSET, 4);
            config.set_f32(ONLINE_HOTWORDS_SCORE_OFFSET, hotword_score.clamp(0.1, 5.0));
        } else {
            config.set_ptr(ONLINE_DECODING_OFFSET, greedy_c.as_ptr());
        }
        config.set_i32(ONLINE_ENABLE_ENDPOINT_OFFSET, 1);
        config.set_f32(ONLINE_RULE1_OFFSET, 2.4);
        config.set_f32(ONLINE_RULE2_OFFSET, 1.2);
        config.set_f32(ONLINE_RULE3_OFFSET, 20.0);

        let ptr = unsafe { (sherpa.create_online_recognizer)(&config) };
        if ptr.is_null() {
            bail!(
                "failed to create online recognizer (encoder {}, decoder {}, joiner {}, tokens {})",
                encoder.display(),
                decoder.display(),
                joiner.display(),
                tokens.display()
            );
        }

        Ok(Self {
            sherpa: Arc::clone(sherpa),
            ptr,
            hotwords_enabled,
        })
    }
}

impl Drop for OnlineRecognizer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.sherpa.destroy_online_recognizer)(self.ptr) };
            self.ptr = ptr::null();
        }
    }
}

mod create;
mod stream;
pub use create::join_hotwords;
pub use stream::{OnlineStream, Transcription};
