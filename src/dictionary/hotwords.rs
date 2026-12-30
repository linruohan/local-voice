use std::sync::Arc;

use super::{hotword_live, unix_secs, Dictionary};

/// The hotword list with the dictionary version and calendar day it was
/// built for; either changing rebuilds it.
#[derive(Debug, Clone)]
pub(super) struct HotwordCache {
    version: u64,
    day: u64,
    words: Arc<Vec<String>>,
}

impl Dictionary {
    /// Canonical terms plus candidate aliases, for hotwords.
    pub fn hotword_terms(&self) -> Vec<String> {
        self.hotword_terms_shared().as_ref().clone()
    }

    pub(crate) fn hotword_terms_shared(&self) -> Arc<Vec<String>> {
        let day = unix_secs() / 86_400;
        {
            let read = self
                .hotwords
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(cache) = read.as_ref() {
                if cache.version == self.data_version && cache.day == day {
                    return Arc::clone(&cache.words);
                }
            }
        }
        let words = Arc::new(self.build_hotword_terms());
        let mut write = self
            .hotwords
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *write = Some(HotwordCache {
            version: self.data_version,
            day,
            words: Arc::clone(&words),
        });
        words
    }

    fn build_hotword_terms(&self) -> Vec<String> {
        let now = unix_secs();
        let mut words = Vec::new();
        for entry in &self.entries {
            if !hotword_live(entry, now) {
                continue;
            }
            if entry.term.chars().count() > 1 {
                words.push(entry.term.clone());
            }
            for alias in &entry.aliases {
                if alias.chars().count() > 1 && !words.iter().any(|word| word == alias) {
                    words.push(alias.clone());
                }
            }
        }
        for pending in &self.pending {
            for word in [&pending.to, &pending.from] {
                if word.chars().count() > 1 && !words.iter().any(|known| known == word) {
                    words.push(word.clone());
                }
            }
        }
        for word in crate::phonetic::builtin_hotwords() {
            if word.chars().count() > 1 && !words.iter().any(|known| known == &word) {
                words.push(word);
            }
        }
        words
    }

    pub(in crate::dictionary) fn sound_pairs(&self) -> Vec<(String, String)> {
        let mut pairs = crate::phonetic::builtin_pairs();
        for entry in &self.entries {
            for alias in entry.variants.iter().chain(entry.aliases.iter()) {
                let alias = alias.trim();
                if alias.chars().count() > 1 {
                    pairs.push((alias.to_string(), entry.term.clone()));
                }
            }
        }
        for pending in &self.pending {
            if pending.from.chars().count() > 1 {
                pairs.push((pending.from.clone(), pending.to.clone()));
            }
        }
        pairs
    }
}
