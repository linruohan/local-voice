use std::ffi::c_void;
use std::ptr;
use std::sync::Arc;

use super::super::layout::ONLINE_RESULT_TEXT_OFFSET;
use super::super::{read_c_string_at, Sherpa};

pub struct OnlineStream {
    pub(super) sherpa: Arc<Sherpa>,
    pub(super) recognizer: *const c_void,
    pub(super) ptr: *const c_void,
}

unsafe impl Send for OnlineStream {}

impl OnlineStream {
    pub fn accept(&self, samples: &[f32], sample_rate: i32) {
        if samples.is_empty() || self.ptr.is_null() {
            return;
        }
        unsafe {
            (self.sherpa.online_accept)(
                self.ptr,
                sample_rate,
                samples.as_ptr(),
                samples.len() as i32,
            );
        }
    }

    pub fn decode_ready(&self) {
        if self.ptr.is_null() {
            return;
        }
        unsafe {
            while (self.sherpa.online_ready)(self.recognizer, self.ptr) != 0 {
                (self.sherpa.decode_online)(self.recognizer, self.ptr);
            }
        }
    }

    pub fn text(&self) -> String {
        if self.ptr.is_null() {
            return String::new();
        }
        unsafe {
            let raw = (self.sherpa.get_online_result)(self.recognizer, self.ptr);
            if raw.is_null() {
                return String::new();
            }
            let text = read_c_string_at(raw, ONLINE_RESULT_TEXT_OFFSET);
            (self.sherpa.destroy_online_result)(raw);
            text
        }
    }

    pub fn finish(&self) {
        if self.ptr.is_null() {
            return;
        }
        unsafe { (self.sherpa.online_finished)(self.ptr) };
        self.decode_ready();
    }

    pub fn reset(&self) {
        if self.ptr.is_null() {
            return;
        }
        unsafe { (self.sherpa.online_reset)(self.recognizer, self.ptr) };
    }

    pub fn is_endpoint(&self) -> bool {
        if self.ptr.is_null() {
            return false;
        }
        unsafe { (self.sherpa.online_is_endpoint)(self.recognizer, self.ptr) != 0 }
    }
}

impl Drop for OnlineStream {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.sherpa.destroy_online_stream)(self.ptr) };
            self.ptr = ptr::null();
        }
    }
}

pub struct Transcription {
    pub text: String,
    pub lang: Option<String>,
}
