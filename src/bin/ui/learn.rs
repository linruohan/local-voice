use std::time::{Duration, Instant};

use super::VoiceApp;

impl VoiceApp {
    pub fn rebuild_dictionary_rows(&mut self) {
        self.learn.dictionary_rows = self
            .dictionary
            .entries
            .iter()
            .map(|entry| {
                let mut parts = entry.variants.clone();
                for alias in &entry.aliases {
                    parts.push(format!("候选:{alias}"));
                }
                let variants = if parts.is_empty() {
                    "—".to_string()
                } else {
                    parts.join("，")
                };
                (entry.term.clone(), variants)
            })
            .collect();
    }

    pub(super) fn record_eval_cases(&self, outcome: &local_voice::dictionary::LearnOutcome) {
        if !self.settings.learn.save_eval_cases {
            return;
        }
        for change in &outcome.applied {
            let _ =
                local_voice::eval::append_eval_case(&self.home, &change.from, &change.to, false);
        }
        for change in &outcome.undone {
            let _ = local_voice::eval::append_eval_case(&self.home, &change.from, &change.to, true);
        }
    }

    pub(super) fn remember_recent(&mut self, text: &str) {
        let app = local_voice::field::foreground_app();
        if !self.learning_allowed(&app) {
            self.runtime.recent_said.clear();
            return;
        }
        let tail: String = text
            .chars()
            .rev()
            .take(60)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if tail.trim().is_empty() {
            return;
        }
        self.runtime
            .recent_said
            .retain(|(known, at, _)| known == &app && at.elapsed() < Duration::from_secs(300));
        self.runtime.recent_said.push((app, Instant::now(), tail));
        if self.runtime.recent_said.len() > 2 {
            let extra = self.runtime.recent_said.len() - 2;
            self.runtime.recent_said.drain(..extra);
        }
    }

    pub(super) fn learning_allowed(&self, app: &str) -> bool {
        self.dictionary.auto_learn && !app.trim().is_empty() && !self.settings.learn_skipped(app)
    }

    pub(super) fn recent_terms(&self, app: &str) -> Vec<String> {
        if !self.learning_allowed(app) {
            return Vec::new();
        }
        let mut nearby = String::new();
        for (known, at, text) in &self.runtime.recent_said {
            if known == app && at.elapsed() < Duration::from_secs(300) {
                nearby.push_str(text);
            }
        }
        local_voice::field::context_terms(&nearby, &self.dictionary.hotword_terms(), 8)
    }

    /// After a learn pass, follow the raw recognition again until the next
    /// manual edit.
    pub(super) fn sync_corrected_to_last(&mut self) {
        self.runtime.corrected = self.runtime.last.clone();
        self.runtime.corrected_mirror = self.runtime.corrected.clone();
        self.runtime.corrected_dirty = false;
    }
}
