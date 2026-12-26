use std::ffi::{c_void, CString};
use std::path::Path;
use std::ptr;
use std::sync::Arc;

use anyhow::{bail, Result};

use super::*;

pub struct SpeakerExtractor {
    sherpa: Arc<Sherpa>,
    ptr: *const c_void,
}

// The extractor is owned and used by a single recognition thread, same
// lifecycle guarantee as `Recognizer`.
unsafe impl Send for SpeakerExtractor {}

impl SpeakerExtractor {
    pub fn new(sherpa: &Arc<Sherpa>, model: &Path) -> Result<Self> {
        let model_c = cstring_path(model)?;
        let provider_c = CString::new("cpu")?;

        let mut config = SpeakerConfig::zeroed();
        config.set_ptr(SPEAKER_MODEL_OFFSET, model_c.as_ptr());
        config.set_i32(SPEAKER_NUM_THREADS_OFFSET, 1);
        config.set_i32(SPEAKER_DEBUG_OFFSET, 0);
        config.set_ptr(SPEAKER_PROVIDER_OFFSET, provider_c.as_ptr());

        let ptr = unsafe { (sherpa.create_extractor)(&config) };
        if ptr.is_null() {
            bail!(
                "failed to create speaker embedding extractor ({})",
                model.display()
            );
        }

        Ok(Self {
            sherpa: Arc::clone(sherpa),
            ptr,
        })
    }

    pub fn dim(&self) -> usize {
        unsafe { (self.sherpa.extractor_dim)(self.ptr).max(0) as usize }
    }

    pub fn embed(&self, samples: &[f32]) -> Option<Vec<f32>> {
        if samples.is_empty() || self.dim() == 0 {
            return None;
        }

        unsafe {
            let stream = (self.sherpa.extractor_stream)(self.ptr);
            if stream.is_null() {
                return None;
            }
            (self.sherpa.online_accept)(
                stream,
                SAMPLE_RATE,
                samples.as_ptr(),
                samples.len() as i32,
            );
            (self.sherpa.online_finished)(stream);

            let ready = (self.sherpa.extractor_ready)(self.ptr, stream) != 0;
            if !ready {
                (self.sherpa.destroy_online_stream)(stream);
                return None;
            }

            let raw = (self.sherpa.extractor_compute)(self.ptr, stream);
            let embedding = if raw.is_null() {
                None
            } else {
                let values = std::slice::from_raw_parts(raw, self.dim()).to_vec();
                (self.sherpa.destroy_embedding)(raw);
                Some(values)
            };

            (self.sherpa.destroy_online_stream)(stream);
            embedding
        }
    }
}

impl Drop for SpeakerExtractor {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.sherpa.destroy_extractor)(self.ptr) };
            self.ptr = ptr::null();
        }
    }
}
