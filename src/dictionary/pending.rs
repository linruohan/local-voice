use super::{unix_secs, Dictionary};

impl Dictionary {
    /// Suggestions for a selected wrong spelling.
    pub fn confirm_pending(&mut self, from: &str, to: &str) -> bool {
        let before = self.pending.len();
        self.pending.retain(|item| {
            !(item.from.eq_ignore_ascii_case(from) && item.to.eq_ignore_ascii_case(to))
        });
        let removed = self.pending.len() != before;
        if removed {
            self.mark_dirty();
        }
        let added = self.add_variant(to, from);
        removed || added
    }

    pub fn drop_pending(&mut self, from: &str, to: &str) -> bool {
        let before = self.pending.len();
        self.pending.retain(|item| {
            !(item.from.eq_ignore_ascii_case(from) && item.to.eq_ignore_ascii_case(to))
        });
        if self.pending.len() != before {
            self.mark_dirty();
            true
        } else {
            false
        }
    }

    /// Remove one wrong spelling from variants, aliases and pending candidates.
    pub fn forget_variant(&mut self, wrong: &str) -> bool {
        let key = wrong.trim();
        if key.is_empty() {
            return false;
        }
        let mut removed = false;
        for entry in &mut self.entries {
            let before = entry.variants.len() + entry.aliases.len();
            entry
                .variants
                .retain(|variant| !variant.trim().eq_ignore_ascii_case(key));
            entry
                .aliases
                .retain(|alias| !alias.eq_ignore_ascii_case(key));
            if entry.variants.len() + entry.aliases.len() != before {
                removed = true;
            }
        }
        let pending_before = self.pending.len();
        self.pending
            .retain(|item| !item.from.eq_ignore_ascii_case(key));
        if self.pending.len() != pending_before {
            removed = true;
        }
        if removed {
            self.mark_dirty();
        }
        removed
    }

    /// Count a later dictation that used a stored term.
    pub fn touch_terms(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let folded = text.to_lowercase();
        let mut changed = false;
        for entry in &mut self.entries {
            let hit = text.contains(&entry.term)
                || (entry.term.is_ascii() && folded.contains(&entry.term.to_lowercase()));
            if hit {
                entry.hits = entry.hits.saturating_add(1);
                entry.last_used = unix_secs();
                changed = true;
            }
        }
        if changed {
            self.mark_dirty();
        }
        changed
    }
}
