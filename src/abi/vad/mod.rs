use std::ffi::{c_void, CString};
use std::path::Path;
use std::ptr;
use std::sync::{Arc, Mutex};

use anyhow::{bail, Result};

use super::*;

pub struct Vad {
    sherpa: Arc<Sherpa>,
    ptr: *const c_void,
    window: usize,
    pending: Mutex<Vec<f32>>,
}

/// sherpa-onnx 1.13.8 advances the VAD state machine once per AcceptWaveform
/// call and ORs every window in that call into a single speech flag. Feeding
/// anything other than one model window therefore shifts segment boundaries.
/// Keep leftovers here and only hand the detector full windows.
mod window;
pub(in crate::abi) use window::{pad_window, take_full_windows};

mod types;
pub use types::{Segment, VadParams};

impl Vad {
    pub fn new(sherpa: &Arc<Sherpa>, model: &Path, params: VadParams) -> Result<Self> {
        let model_c = cstring_path(model)?;
        let provider_c = CString::new("cpu")?;

        let mut config = VadConfig::zeroed();
        config.set_ptr(VAD_MODEL_OFFSET, model_c.as_ptr());
        config.set_f32(VAD_THRESHOLD_OFFSET, params.threshold);
        config.set_f32(VAD_MIN_SILENCE_OFFSET, params.min_silence);
        config.set_f32(VAD_MIN_SPEECH_OFFSET, params.min_speech);
        config.set_i32(VAD_WINDOW_SIZE_OFFSET, params.window_size);
        config.set_f32(VAD_MAX_SPEECH_OFFSET, params.max_speech);
        config.set_i32(VAD_SAMPLE_RATE_OFFSET, SAMPLE_RATE);
        config.set_i32(VAD_NUM_THREADS_OFFSET, 1);
        config.set_ptr(VAD_PROVIDER_OFFSET, provider_c.as_ptr());
        config.set_i32(VAD_DEBUG_OFFSET, 0);

        let ptr = unsafe { (sherpa.create_vad)(&config, params.buffer_seconds) };
        if ptr.is_null() {
            bail!(
                "failed to create voice activity detector ({})",
                model.display()
            );
        }

        let window = params.window_size.max(1) as usize;
        Ok(Self {
            sherpa: Arc::clone(sherpa),
            ptr,
            window,
            pending: Mutex::new(Vec::with_capacity(window)),
        })
    }

    pub fn accept(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.extend_from_slice(samples);
        let ptr = self.ptr;
        let accept = self.sherpa.vad_accept;
        take_full_windows(&mut pending, self.window, |window| unsafe {
            accept(ptr, window.as_ptr(), window.len() as i32);
        });
    }

    pub fn is_empty(&self) -> bool {
        unsafe { (self.sherpa.vad_empty)(self.ptr) != 0 }
    }

    pub fn detected(&self) -> bool {
        unsafe { (self.sherpa.vad_detected)(self.ptr) != 0 }
    }

    pub fn front(&self) -> Option<Segment> {
        let raw = unsafe { (self.sherpa.vad_front)(self.ptr) };
        if raw.is_null() {
            return None;
        }
        unsafe {
            let segment = &*raw;
            let count = segment.n.max(0) as usize;
            let samples = if count == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(segment.samples, count).to_vec()
            };
            let start = segment.start;
            (self.sherpa.destroy_segment)(raw);
            Some(Segment { start, samples })
        }
    }

    pub fn pop(&self) {
        unsafe { (self.sherpa.vad_pop)(self.ptr) };
    }

    pub fn flush(&self) {
        {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            // 1.13.8 Flush() emits the open segment from processed windows and
            // drops whatever is still sitting in the detector's leftover
            // buffer. Pad the tail so the last syllable is classified.
            if pad_window(&mut pending, self.window) {
                unsafe {
                    (self.sherpa.vad_accept)(self.ptr, pending.as_ptr(), pending.len() as i32)
                };
                pending.clear();
            }
        }
        unsafe { (self.sherpa.vad_flush)(self.ptr) };
    }

    pub fn reset(&self) {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        unsafe { (self.sherpa.vad_reset)(self.ptr) };
    }
}

impl Drop for Vad {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.sherpa.destroy_vad)(self.ptr) };
            self.ptr = ptr::null();
        }
    }
}
