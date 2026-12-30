use super::diff::diff_changes;
use super::rules::{is_auto_promotable, is_learnable};
use super::{tail_chars, unix_secs, Change, Dictionary, LearnOutcome, Pending, LEARN_MAX_CHARS};

impl Dictionary {
    pub fn learn(&mut self, heard: &str, corrected: &str) -> Vec<Change> {
        self.learn_outcome(heard, corrected).applied
    }

    pub fn learn_outcome(&mut self, heard: &str, corrected: &str) -> LearnOutcome {
        let heard = heard.trim();
        let corrected = corrected.trim();
        if heard.is_empty() || corrected.is_empty() || heard == corrected {
            return LearnOutcome::default();
        }

        // With the 4000-character UI history an unrestricted diff would walk
        // a huge table per edit, so cap the compared text; `diff_changes`
        // then keeps its LCS rows as one bit per column (O(n*m/64), ~180 KB
        // at this cap). Unaligned tails simply produce fewer learnable
        // changes after the is_learnable filter.
        let heard = tail_chars(heard, LEARN_MAX_CHARS);
        let corrected = tail_chars(corrected, LEARN_MAX_CHARS);

        let changes = diff_changes(&heard, &corrected);
        let mut outcome = LearnOutcome::default();
        for change in changes {
            if !is_learnable(&change) {
                continue;
            }
            if self.undo_replacement(&change) {
                outcome.undone.push(change);
                continue;
            }
            let known = self
                .term(&change.to)
                .map(|entry| {
                    entry
                        .variants
                        .iter()
                        .any(|candidate| candidate.eq_ignore_ascii_case(&change.from))
                })
                .unwrap_or(false);
            if known {
                outcome.known.push(change);
                continue;
            }
            if let Some(index) = self.pending.iter().position(|item| {
                item.from.eq_ignore_ascii_case(&change.from)
                    && item.to.eq_ignore_ascii_case(&change.to)
            }) {
                self.pending[index].seen = self.pending[index].seen.saturating_add(1);
                self.pending[index].seen_at = unix_secs();
                if self.pending[index].seen >= 2 {
                    if !is_auto_promotable(&change) {
                        self.mark_dirty();
                        outcome.pending.push(change);
                        continue;
                    }
                    if self.add_variant(&change.to, &change.from) {
                        if let Some(entry) = self
                            .entries
                            .iter_mut()
                            .find(|entry| entry.term == change.to)
                        {
                            entry.hits += 1;
                            if entry.auto {
                                entry.confirmed_at = unix_secs();
                            }
                        }
                        outcome.applied.push(change);
                    }
                } else {
                    self.mark_dirty();
                    outcome.pending.push(change);
                }
                continue;
            }
            self.pending.push(Pending {
                from: change.from.clone(),
                to: change.to.clone(),
                seen: 1,
                seen_at: unix_secs(),
            });
            self.mark_dirty();
            outcome.pending.push(change);
        }
        outcome
    }
}
