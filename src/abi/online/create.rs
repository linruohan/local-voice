use std::ffi::CString;
use std::sync::Arc;

use anyhow::{bail, Result};

use super::stream::OnlineStream;
use super::OnlineRecognizer;

impl OnlineRecognizer {
    pub fn create_stream(&self) -> Result<OnlineStream> {
        self.create_stream_with_hotwords(&[])
    }

    pub fn create_stream_with_hotwords(&self, hotwords: &[String]) -> Result<OnlineStream> {
        let joined = hotwords
            .iter()
            .map(|word| word.trim())
            .filter(|word| word.chars().count() > 1)
            .collect::<Vec<_>>()
            .join("/");
        let stream = if self.hotwords_enabled && !joined.is_empty() {
            if let Some(create) = self.sherpa.create_online_stream_with_hotwords {
                let hotwords_c = CString::new(joined)?;
                unsafe { create(self.ptr, hotwords_c.as_ptr()) }
            } else {
                unsafe { (self.sherpa.create_online_stream)(self.ptr) }
            }
        } else {
            unsafe { (self.sherpa.create_online_stream)(self.ptr) }
        };
        if stream.is_null() {
            bail!("failed to create online stream");
        }
        Ok(OnlineStream {
            sherpa: Arc::clone(&self.sherpa),
            recognizer: self.ptr,
            ptr: stream,
        })
    }
}
