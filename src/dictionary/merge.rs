use super::Dictionary;

impl Dictionary {
    /// Copy terms, variants and aliases that this dictionary does not already have.
    pub fn merge_from(&mut self, other: &Dictionary) -> usize {
        let mut added = 0usize;
        for entry in &other.entries {
            if self.add_term(&entry.term) {
                added += 1;
            }
            for variant in &entry.variants {
                if self.add_variant(&entry.term, variant) {
                    added += 1;
                }
            }
            for alias in &entry.aliases {
                if self.add_alias(&entry.term, alias) {
                    added += 1;
                }
            }
        }
        added
    }

    /// Replace terms, variants and aliases with the imported dictionary.
    /// Learning switches on this dictionary stay as they are.
    pub fn replace_from(&mut self, other: &Dictionary) -> usize {
        self.entries = other.entries.clone();
        self.pending = other.pending.clone();
        self.name_evidence = other.name_evidence.clone();
        self.normalize_variants();
        self.mark_dirty();
        self.entries.len()
    }

    pub fn remove(&mut self, term: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.term != term);
        let pending_before = self.pending.len();
        self.pending.retain(|item| item.to != term);
        let removed = self.entries.len() != before || self.pending.len() != pending_before;
        if removed {
            self.mark_dirty();
        }
        removed
    }

    pub fn clear(&mut self) {
        let was_empty =
            self.entries.is_empty() && self.pending.is_empty() && self.name_evidence.is_empty();
        self.entries.clear();
        self.pending.clear();
        self.name_evidence.clear();
        if !was_empty {
            self.mark_dirty();
        }
    }
}
