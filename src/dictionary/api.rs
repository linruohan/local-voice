use super::{split_variants, Dictionary, Entry};

impl Dictionary {
    pub fn undo_auto_term(&mut self, term: &str) -> bool {
        let term = term.trim();
        if term.is_empty() {
            return false;
        }
        if self.term(term).is_some_and(|entry| entry.auto) {
            return self.remove(term);
        }
        let Some(index) = self.entries.iter().position(|entry| {
            entry.auto
                && entry
                    .aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(term))
        }) else {
            return false;
        };
        let drop_entry = {
            let entry = &mut self.entries[index];
            let before = entry.aliases.len();
            entry
                .aliases
                .retain(|alias| !alias.eq_ignore_ascii_case(term));
            if entry.aliases.len() == before {
                return false;
            }
            entry.aliases.is_empty() && entry.variants.is_empty()
        };
        if drop_entry {
            let gone = self.entries[index].term.clone();
            self.entries.remove(index);
            self.pending.retain(|item| item.to != gone);
        }
        self.mark_dirty();
        true
    }

    /// Canonical spellings offered to the streaming decoder as hotwords.
    pub fn add_term(&mut self, term: &str) -> bool {
        let term = term.trim();
        if term.is_empty() || self.term(term).is_some() {
            return false;
        }
        self.entries.push(Entry {
            term: term.to_string(),
            variants: Vec::new(),
            aliases: Vec::new(),
            hits: 0,
            last_used: 0,
            ignored: 0,
            auto: false,
            confirmed_at: 0,
        });
        self.mark_dirty();
        true
    }

    /// Add one or several variants; several can be given separated by commas.
    pub fn add_variants(&mut self, term: &str, input: &str) -> usize {
        let mut added = 0usize;
        for variant in split_variants(input) {
            if self.add_variant(term, &variant) {
                added += 1;
            }
        }
        added
    }
}
