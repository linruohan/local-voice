use std::sync::Arc;

use super::{Dictionary, Entry};

impl Dictionary {
    pub fn term(&self, term: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.term == term)
    }

    /// A shortcut-added term can be removed again when it has no variants.
    pub fn shortcut_removable(&self, term: &str) -> bool {
        self.term(term)
            .is_some_and(|entry| entry.variants.is_empty() && entry.aliases.is_empty())
    }

    pub fn terms(&self) -> Vec<String> {
        self.compiled_index().terms.as_ref().clone()
    }

    /// Terms reused by letter joining on the preview path.
    pub fn letter_terms(&self) -> Vec<String> {
        self.terms()
    }

    /// Shared compiled terms, reused until the dictionary content changes.
    pub fn letter_terms_shared(&self) -> Arc<Vec<String>> {
        Arc::clone(&self.compiled_index().terms)
    }

    pub fn variant_count(&self) -> usize {
        self.entries.iter().map(|entry| entry.variants.len()).sum()
    }
}
