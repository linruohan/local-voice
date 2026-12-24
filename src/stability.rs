//! Hold suffix rewrites of a live draft until they stay still.
//!
//! Streaming ASR often revises the last few characters. Appending new text is
//! safe to type immediately; replacing a suffix waits until the same revision
//! has survived [`STABLE_AFTER`]. The final transcript always bypasses the wait.

use std::time::{Duration, Instant};

pub const STABLE_AFTER: Duration = Duration::from_millis(550);

#[derive(Debug, Default)]
pub struct Draft {
    shown: String,
    pending: Option<(String, Instant)>,
}

impl Draft {
    pub fn reset(&mut self) {
        self.shown.clear();
        self.pending = None;
    }

    /// Observe a new draft. Returns the text that should be typed now.
    pub fn observe(&mut self, next: &str, now: Instant) -> Option<String> {
        if next == self.shown {
            self.pending = None;
            return None;
        }
        if next.is_empty() || self.shown.is_empty() || next.starts_with(&self.shown) {
            self.shown = next.to_string();
            self.pending = None;
            return Some(self.shown.clone());
        }
        match &self.pending {
            Some((pending, since))
                if pending == next && now.duration_since(*since) >= STABLE_AFTER =>
            {
                self.shown = next.to_string();
                self.pending = None;
                Some(self.shown.clone())
            }
            Some((pending, _)) if pending == next => None,
            _ => {
                self.pending = Some((next.to_string(), now));
                None
            }
        }
    }

    /// Flush a rewrite that has waited long enough.
    pub fn flush(&mut self, now: Instant) -> Option<String> {
        let (pending, since) = self.pending.as_ref()?;
        if now.duration_since(*since) < STABLE_AFTER {
            return None;
        }
        let text = pending.clone();
        self.shown = text.clone();
        self.pending = None;
        Some(text)
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Final text skips the debounce.
    pub fn commit(&mut self, next: &str) -> String {
        self.pending = None;
        self.shown = next.to_string();
        self.shown.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_immediately_and_waits_on_rewrites() {
        let mut draft = Draft::default();
        let t0 = Instant::now();
        assert_eq!(draft.observe("今天", t0).as_deref(), Some("今天"));
        assert_eq!(draft.observe("今天天气", t0).as_deref(), Some("今天天气"));
        assert!(draft.observe("今天天晴", t0).is_none());
        assert!(draft.pending());
        assert!(draft.flush(t0 + Duration::from_millis(200)).is_none());
        assert_eq!(
            draft.flush(t0 + Duration::from_millis(550)).as_deref(),
            Some("今天天晴")
        );
        assert_eq!(draft.commit("今天天气不错。"), "今天天气不错。");
        assert!(!draft.pending());
    }
}
