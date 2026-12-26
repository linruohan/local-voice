use std::ffi::c_char;
use std::ptr;

use super::offsets::*;

#[repr(C, align(8))]
pub(crate) struct RecognizerConfig([u8; RECOGNIZER_CONFIG_SIZE]);

#[repr(C, align(8))]
pub(crate) struct VadConfig([u8; VAD_CONFIG_SIZE]);

#[repr(C, align(8))]
pub(crate) struct SpeakerConfig([u8; SPEAKER_CONFIG_SIZE]);

impl RecognizerConfig {
    pub fn zeroed() -> Self {
        Self([0u8; RECOGNIZER_CONFIG_SIZE])
    }

    pub fn feat(&mut self, sample_rate: i32, feature_dim: i32) {
        self.set_i32(0, sample_rate);
        self.set_i32(4, feature_dim);
    }

    pub fn set_i32(&mut self, offset: usize, value: i32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut i32;
            ptr::write_unaligned(slot, value);
        }
    }

    pub fn set_ptr(&mut self, offset: usize, value: *const c_char) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut *const c_char;
            ptr::write_unaligned(slot, value);
        }
    }

    pub fn set_f32(&mut self, offset: usize, value: f32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut f32;
            ptr::write_unaligned(slot, value);
        }
    }
}

impl VadConfig {
    pub fn zeroed() -> Self {
        Self([0u8; VAD_CONFIG_SIZE])
    }

    pub fn set_f32(&mut self, offset: usize, value: f32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut f32;
            ptr::write_unaligned(slot, value);
        }
    }

    pub fn set_i32(&mut self, offset: usize, value: i32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut i32;
            ptr::write_unaligned(slot, value);
        }
    }

    pub fn set_ptr(&mut self, offset: usize, value: *const c_char) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut *const c_char;
            ptr::write_unaligned(slot, value);
        }
    }
}

#[repr(C, align(8))]
pub(crate) struct OnlineRecognizerConfig([u8; ONLINE_CONFIG_SIZE]);

impl OnlineRecognizerConfig {
    pub fn zeroed() -> Self {
        Self([0u8; ONLINE_CONFIG_SIZE])
    }

    pub fn feat(&mut self, sample_rate: i32, feature_dim: i32) {
        self.set_i32(0, sample_rate);
        self.set_i32(4, feature_dim);
    }

    pub fn set_i32(&mut self, offset: usize, value: i32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut i32;
            ptr::write_unaligned(slot, value);
        }
    }

    pub fn set_ptr(&mut self, offset: usize, value: *const c_char) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut *const c_char;
            ptr::write_unaligned(slot, value);
        }
    }

    pub fn set_f32(&mut self, offset: usize, value: f32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut f32;
            ptr::write_unaligned(slot, value);
        }
    }
}

impl SpeakerConfig {
    pub fn zeroed() -> Self {
        Self([0u8; SPEAKER_CONFIG_SIZE])
    }

    pub fn set_i32(&mut self, offset: usize, value: i32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut i32;
            ptr::write_unaligned(slot, value);
        }
    }

    pub fn set_ptr(&mut self, offset: usize, value: *const c_char) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut *const c_char;
            ptr::write_unaligned(slot, value);
        }
    }
}
