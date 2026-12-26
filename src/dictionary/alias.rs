use super::Dictionary;

impl Dictionary {
    pub fn add_alias(&mut self, term: &str, alias: &str) -> bool {
        let term = term.trim();
        let alias = alias.trim();
        if term.is_empty() || alias.is_empty() || term.eq_ignore_ascii_case(alias) {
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
            .any(|known| known.eq_ignore_ascii_case(alias))
            || entry
                .aliases
                .iter()
                .any(|known| known.eq_ignore_ascii_case(alias))
        {
            return false;
        }
        entry.aliases.push(alias.to_string());
        self.mark_dirty();
        true
    }

    /// A known wrong spelling near the end of a finished utterance.
    pub fn move_variant(&mut self, variant: &str, to_term: &str) -> bool {
        let key = variant.trim();
        if key.is_empty() || to_term.trim().is_empty() {
            return false;
        }
        for entry in &mut self.entries {
            entry
                .variants
                .retain(|known| !known.trim().eq_ignore_ascii_case(key));
        }
        self.mark_dirty();
        self.add_variant(to_term, variant)
    }
}
