use super::{split_variants, unix_secs, Dictionary};

impl Dictionary {
    pub fn add_variant(&mut self, term: &str, variant: &str) -> bool {
        let term = term.trim();
        let variant = if variant != variant.trim() && !variant.trim().is_empty() {
            variant
        } else {
            variant.trim()
        };
        if term.is_empty() || variant.trim().is_empty() || term == variant.trim() {
            return false;
        }
        if self.term(term).is_none() {
            self.add_term(term);
        }
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.term == term) else {
            return false;
        };
        if entry
            .variants
            .iter()
            .any(|known| known.eq_ignore_ascii_case(variant))
        {
            return false;
        }
        entry.variants.push(variant.to_string());
        entry
            .aliases
            .retain(|alias| !alias.eq_ignore_ascii_case(variant.trim()));
        self.pending.retain(|item| {
            !(item.to.eq_ignore_ascii_case(term) && item.from.eq_ignore_ascii_case(variant.trim()))
        });
        if entry.auto {
            entry.confirmed_at = unix_secs();
        }
        self.mark_dirty();
        true
    }

    /// Replace the automatic variants of an existing term.
    pub fn replace_variants(&mut self, term: &str, input: &str) -> bool {
        let term = term.trim();
        if term.is_empty() || self.term(term).is_none() {
            return false;
        }
        let next = split_variants(input);
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.term == term) else {
            return false;
        };
        if entry.variants == next {
            return false;
        }
        entry.variants = next;
        self.mark_dirty();
        true
    }
}
