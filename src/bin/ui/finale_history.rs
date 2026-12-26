use std::time::Instant;

use super::{append_history, VoiceApp};

impl VoiceApp {
    pub(super) fn record_final(&mut self, text: &str, committed: &str) {
        if !text.is_empty() {
            if self.runtime.corrected != self.runtime.corrected_mirror {
                // 用户改过但还没学习，不要把手改覆盖掉。
                self.runtime.corrected_dirty = true;
            }
            append_history(&mut self.runtime.last, &text);
            if self.runtime.corrected_dirty {
                append_history(&mut self.runtime.corrected, &text);
            } else {
                self.runtime.corrected = self.runtime.last.clone();
            }
            self.runtime.corrected_mirror = self.runtime.corrected.clone();
            self.learn.last_edit = Some(Instant::now());
        }
        if !committed.is_empty() && self.dictionary.touch_terms(&committed) {
            self.save_dictionary();
        }
        if !committed.is_empty() {
            self.remember_recent(&committed);
        }
    }
}
