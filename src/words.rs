//! Explicit selection shortcuts and a short-lived temporary-name bucket.
//!
//! A shortcut only acts on the word the user selected. Temporary names stay
//! in memory, expire after 30 minutes, and do not follow the user into
//! another application.

use std::time::{Duration, Instant};

/// Temporary names last this long, matching LocalDictation's session bucket.
pub const TEMP_TTL: Duration = Duration::from_secs(30 * 60);
/// At most this many temporary names are kept for the current application.
pub const TEMP_LIMIT: usize = 8;

/// Explicit selection only. Never save a sentence, URL, address, number or token.
pub fn is_short_word(word: &str) -> bool {
    let word = word.trim();
    (2..=32).contains(&word.chars().count())
        && word.starts_with(char::is_alphabetic)
        && word.ends_with(char::is_alphanumeric)
        && word
            .chars()
            .all(|ch| ch.is_alphabetic() || ch.is_ascii_digit() || matches!(ch, '-' | '\''))
        && !word
            .as_bytes()
            .windows(5)
            .any(|window| window.iter().all(u8::is_ascii_digit))
}

#[derive(Debug, Default)]
pub struct TempWords {
    app: String,
    terms: Vec<(String, Instant)>,
}

impl TempWords {
    pub fn remember(&mut self, app: &str, term: &str, now: Instant) {
        if self.app != app {
            self.terms.clear();
            self.app = app.to_string();
        }
        self.terms.retain(|(known, _)| known != term);
        self.terms.insert(0, (term.to_string(), now + TEMP_TTL));
        self.terms.truncate(TEMP_LIMIT);
    }

    pub fn forget(&mut self, term: &str) -> bool {
        let before = self.terms.len();
        self.terms.retain(|(known, _)| known != term);
        if self.terms.is_empty() {
            self.app.clear();
        }
        self.terms.len() != before
    }

    pub fn expire(&mut self, now: Instant) {
        self.terms.retain(|(_, until)| *until > now);
        if self.terms.is_empty() {
            self.app.clear();
        }
    }

    /// Names still valid for this application. Switching apps clears the bucket.
    pub fn active(&mut self, app: &str, now: Instant) -> Vec<String> {
        if app != self.app {
            self.terms.clear();
            self.app.clear();
            return Vec::new();
        }
        self.expire(now);
        self.terms.iter().map(|(term, _)| term.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_words_accept_names_and_reject_sentences() {
        assert!(is_short_word("秦海洋"));
        assert!(is_short_word("Silero"));
        assert!(is_short_word("GPT-4"));
        assert!(!is_short_word("今"));
        assert!(!is_short_word("今天天气不错。"));
        assert!(!is_short_word("hello world"));
        assert!(!is_short_word("user@example.com"));
        assert!(!is_short_word("12345"));
        assert!(!is_short_word("A12345"));
    }

    #[test]
    fn temporary_words_expire_and_stay_in_one_app() {
        let mut words = TempWords::default();
        let now = Instant::now();
        words.remember("notepad.exe", "Silero", now);
        words.remember("notepad.exe", "Silero", now);
        assert_eq!(words.active("notepad.exe", now), ["Silero"]);
        assert!(words.active("notepad.exe", now + TEMP_TTL).is_empty());
        words.remember("notepad.exe", "Sherpa", now);
        assert!(words.active("chrome.exe", now).is_empty());
        assert!(words.active("notepad.exe", now).is_empty());
    }

    #[test]
    fn forget_removes_only_the_named_temporary_word() {
        let mut words = TempWords::default();
        let now = Instant::now();
        words.remember("code.exe", "Campplus", now);
        words.remember("code.exe", "Silero", now);
        assert!(words.forget("Silero"));
        assert_eq!(words.active("code.exe", now), ["Campplus"]);
        assert!(!words.forget("missing"));
    }
}
