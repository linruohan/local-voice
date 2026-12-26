use super::{summarize_changes, VoiceApp, AUTO_LEARN_DELAY};

impl VoiceApp {
    /// Auto-learn: once the user has left the correction box alone for a
    /// moment, write the accepted differences into the dictionary. A button
    /// for the same action still exists; this just removes the need to click
    /// it. Classified feedback matches the manual flow.
    pub(super) fn poll_auto_learn(&mut self) {
        if !self.dictionary.auto_learn
            || !self.runtime.corrected_dirty
            || self.runtime.last.is_empty()
        {
            return;
        }
        if self
            .settings
            .learn_skipped(&local_voice::field::foreground_app())
        {
            return;
        }
        let Some(edited_at) = self.learn.last_edit else {
            return;
        };
        if edited_at.elapsed() < AUTO_LEARN_DELAY {
            return;
        }
        let outcome = self
            .dictionary
            .learn_outcome(&self.runtime.last, &self.runtime.corrected);
        self.record_eval_cases(&outcome);
        if !outcome.applied.is_empty() || !outcome.pending.is_empty() || !outcome.undone.is_empty()
        {
            self.save_dictionary();
        }
        if !outcome.applied.is_empty() {
            self.status = format!("已确认并生效 {}", summarize_changes(&outcome.applied));
            self.sync_corrected_to_last();
        } else if !outcome.undone.is_empty() {
            self.status = format!("已撤销 {}", summarize_changes(&outcome.undone));
            self.sync_corrected_to_last();
        } else if !outcome.pending.is_empty() {
            self.status = format!(
                "已记下候选 {}，再改一次才会生效",
                summarize_changes(&outcome.pending)
            );
            self.sync_corrected_to_last();
        } else if !outcome.known.is_empty() {
            self.status = format!(
                "这处差别词库已经记过了：{}",
                summarize_changes(&outcome.known)
            );
            self.sync_corrected_to_last();
        } else {
            // Nothing learnable (punctuation-only edits, for example); sync
            // quietly instead of nagging.
            self.sync_corrected_to_last();
        }
    }
}
