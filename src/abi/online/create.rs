use std::ffi::CString;
use std::sync::Arc;

use anyhow::{bail, Result};

use super::stream::OnlineStream;
use super::OnlineRecognizer;

/// Join hotword words into the `word/word` form sherpa-onnx's stream creator
/// expects, dropping blanks and single characters.
pub fn join_hotwords(hotwords: &[String]) -> String {
    hotwords
        .iter()
        .map(|word| word.trim())
        .filter(|word| word.chars().count() > 1)
        .collect::<Vec<_>>()
        .join("/")
}

impl OnlineRecognizer {
    pub fn create_stream(&self) -> Result<OnlineStream> {
        self.create_stream_with_joined_hotwords("")
    }

    pub fn create_stream_with_hotwords(&self, hotwords: &[String]) -> Result<OnlineStream> {
        self.create_stream_with_joined_hotwords(&join_hotwords(hotwords))
    }

    /// Create a stream from hotwords already joined by [`join_hotwords`], so
    /// callers that keep the joined form cached do not rebuild it per stream.
    pub fn create_stream_with_joined_hotwords(&self, joined: &str) -> Result<OnlineStream> {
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
