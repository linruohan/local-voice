use super::{Change, Dictionary};

impl Dictionary {
    /// If the user turns a confirmed replacement back into the original wording,
    /// drop that variant so a one-off mistake does not keep rewriting later text.
    pub(super) fn undo_replacement(&mut self, change: &Change) -> bool {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.term.eq_ignore_ascii_case(&change.from))
        else {
            return false;
        };
        let before = entry.variants.len();
        entry
            .variants
            .retain(|variant| !variant.eq_ignore_ascii_case(&change.to));
        if entry.variants.len() == before {
            return false;
        }
        entry.ignored = entry.ignored.saturating_add(1);
        if entry.variants.is_empty() {
            let term = entry.term.clone();
            self.entries.retain(|item| item.term != term);
        }
        self.pending.retain(|item| {
            !(item.to.eq_ignore_ascii_case(&change.from)
                && item.from.eq_ignore_ascii_case(&change.to))
        });
        self.mark_dirty();
        true
    }
}
