use std::ffi::{c_void, CString};
use std::path::Path;
use std::ptr;
use std::sync::Arc;

use anyhow::{bail, Result};

use super::*;

pub struct Recognizer {
    sherpa: Arc<Sherpa>,
    ptr: *const c_void,
}

unsafe impl Send for Recognizer {}

impl Recognizer {
    pub fn new(
        sherpa: &Arc<Sherpa>,
        model: &Path,
        tokens: &Path,
        language: Option<&str>,
        num_threads: i32,
    ) -> Result<Self> {
        let model_c = cstring_path(model)?;
        let tokens_c = cstring_path(tokens)?;
        let language_c = match language {
            Some(value) if !value.is_empty() => Some(CString::new(value)?),
            _ => None,
        };
        let provider_c = CString::new("cpu")?;
        let decoding_c = CString::new("greedy_search")?;

        let mut config = RecognizerConfig::zeroed();
        config.feat(SAMPLE_RATE, FEATURE_DIM);
        config.set_ptr(MODEL_TOKENS_OFFSET, tokens_c.as_ptr());
        config.set_i32(MODEL_NUM_THREADS_OFFSET, num_threads.max(1));
        config.set_i32(MODEL_DEBUG_OFFSET, 0);
        config.set_ptr(MODEL_PROVIDER_OFFSET, provider_c.as_ptr());
        config.set_ptr(SENSE_VOICE_MODEL_OFFSET, model_c.as_ptr());
        config.set_ptr(
            SENSE_VOICE_LANGUAGE_OFFSET,
            language_c
                .as_ref()
                .map(|value| value.as_ptr())
                .unwrap_or(ptr::null()),
        );
        config.set_i32(SENSE_VOICE_ITN_OFFSET, 1);
        config.set_ptr(DECODING_METHOD_OFFSET, decoding_c.as_ptr());

        let ptr = unsafe { (sherpa.create_recognizer)(&config) };
        if ptr.is_null() {
            bail!(
                "failed to create offline recognizer (model {}, tokens {})",
                model.display(),
                tokens.display()
            );
        }

        Ok(Self {
            sherpa: Arc::clone(sherpa),
            ptr,
        })
    }

    /// Qwen3-ASR (0.6B int8): conv frontend, encoder, decoder with KV cache,
    /// and the tokenizer directory (vocab.json / merges.txt /
    /// tokenizer_config.json). Greedy decoding with temperature 0.
    pub fn new_qwen3(
        sherpa: &Arc<Sherpa>,
        conv_frontend: &Path,
        encoder: &Path,
        decoder: &Path,
        tokenizer_dir: &Path,
        num_threads: i32,
    ) -> Result<Self> {
        if !tokenizer_dir.is_dir() {
            bail!(
                "Qwen3-ASR tokenizer directory is missing: {}",
                tokenizer_dir.display()
            );
        }
        let conv_c = cstring_path(conv_frontend)?;
        let encoder_c = cstring_path(encoder)?;
        let decoder_c = cstring_path(decoder)?;
        let tokenizer_c = cstring_path(tokenizer_dir)?;
        let provider_c = CString::new("cpu")?;
        let decoding_c = CString::new("greedy_search")?;
        let model_type_c = CString::new("qwen3_asr")?;

        let mut config = RecognizerConfig::zeroed();
        config.feat(SAMPLE_RATE, FEATURE_DIM);
        config.set_i32(MODEL_NUM_THREADS_OFFSET, num_threads.max(1));
        config.set_i32(MODEL_DEBUG_OFFSET, 0);
        config.set_ptr(MODEL_PROVIDER_OFFSET, provider_c.as_ptr());
        config.set_ptr(MODEL_TYPE_OFFSET, model_type_c.as_ptr());
        config.set_ptr(QWEN3_CONV_FRONTEND_OFFSET, conv_c.as_ptr());
        config.set_ptr(QWEN3_ENCODER_OFFSET, encoder_c.as_ptr());
        config.set_ptr(QWEN3_DECODER_OFFSET, decoder_c.as_ptr());
        config.set_ptr(QWEN3_TOKENIZER_OFFSET, tokenizer_c.as_ptr());
        config.set_i32(QWEN3_MAX_TOTAL_LEN_OFFSET, 2048);
        config.set_i32(QWEN3_MAX_NEW_TOKENS_OFFSET, 512);
        config.set_f32(QWEN3_TEMPERATURE_OFFSET, 0.0);
        config.set_f32(QWEN3_TOP_P_OFFSET, 1.0);
        config.set_i32(QWEN3_SEED_OFFSET, 42);
        config.set_ptr(QWEN3_HOTWORDS_OFFSET, ptr::null());
        config.set_ptr(DECODING_METHOD_OFFSET, decoding_c.as_ptr());

        let ptr = unsafe { (sherpa.create_recognizer)(&config) };
        if ptr.is_null() {
            bail!(
                "failed to create Qwen3-ASR recognizer (encoder {}, tokenizer {})",
                encoder.display(),
                tokenizer_dir.display()
            );
        }
        Ok(Self {
            sherpa: Arc::clone(sherpa),
            ptr,
        })
    }

    pub fn transcribe(&self, samples: &[f32], sample_rate: i32) -> Result<Transcription> {
        if samples.is_empty() {
            return Ok(Transcription {
                text: String::new(),
                lang: None,
            });
        }

        let stream = unsafe { (self.sherpa.create_stream)(self.ptr) };
        if stream.is_null() {
            bail!("failed to create offline stream");
        }

        unsafe {
            (self.sherpa.accept)(stream, sample_rate, samples.as_ptr(), samples.len() as i32);
            (self.sherpa.decode)(self.ptr, stream);

            let raw = (self.sherpa.get_result)(stream);
            let transcription = if raw.is_null() {
                Transcription {
                    text: String::new(),
                    lang: None,
                }
            } else {
                let text = read_c_string_at(raw, RESULT_TEXT_OFFSET);
                let lang = read_c_string_at(raw, RESULT_LANG_OFFSET);
                (self.sherpa.destroy_result)(raw);
                Transcription {
                    text,
                    lang: super::normalize_tag(&lang),
                }
            };

            (self.sherpa.destroy_stream)(stream);
            Ok(transcription)
        }
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.sherpa.destroy_recognizer)(self.ptr) };
            self.ptr = ptr::null();
        }
    }
}
