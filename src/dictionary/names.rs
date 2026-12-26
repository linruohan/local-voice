use super::rules_name::han_english_name;
use super::{unix_secs, Change, Dictionary, LearnOutcome, NameEvidence, PENDING_TTL_SECS};

impl Dictionary {
    /// First field edit becomes a hotword alias. A later independent edit can
    /// still promote the pair when it meets the stricter auto-learn rules.
    pub fn learn_hotword_evidence(&mut self, heard: &str, corrected: &str) -> LearnOutcome {
        self.learn_hotword_evidence_in(heard, corrected, "")
    }

    pub fn learn_hotword_evidence_in(
        &mut self,
        heard: &str,
        corrected: &str,
        app: &str,
    ) -> LearnOutcome {
        if let Some((han, latin)) = han_english_name(heard, corrected) {
            return self.record_name_evidence(&han, &latin, app);
        }
        let outcome = self.learn_outcome(heard, corrected);
        for change in outcome.pending.iter().chain(outcome.applied.iter()) {
            let created = self.term(&change.to).is_none();
            if self.add_alias(&change.to, &change.from) && created {
                if let Some(entry) = self
                    .entries
                    .iter_mut()
                    .find(|entry| entry.term == change.to)
                {
                    entry.auto = true;
                    self.mark_dirty();
                }
            }
        }
        outcome
    }

    fn record_name_evidence(&mut self, han: &str, latin: &str, app: &str) -> LearnOutcome {
        let mut outcome = LearnOutcome::default();
        let change = Change {
            from: han.to_string(),
            to: latin.to_string(),
        };
        let app = app.trim();
        if app.is_empty() {
            outcome.pending.push(change);
            return outcome;
        }
        let now = unix_secs();
        self.name_evidence.retain(|item| {
            item.seen_at == 0 || now.saturating_sub(item.seen_at) <= PENDING_TTL_SECS
        });
        if let Some(index) = self.name_evidence.iter().position(|item| {
            item.from == han
                && item.to.eq_ignore_ascii_case(latin)
                && item.app.eq_ignore_ascii_case(app)
        }) {
            self.name_evidence.remove(index);
            let created = self.term(latin).is_none();
            if self.add_alias(latin, han) && created {
                if let Some(entry) = self.entries.iter_mut().find(|entry| entry.term == latin) {
                    entry.auto = true;
                    self.mark_dirty();
                }
            }
            self.mark_dirty();
            outcome.pending.push(change);
            return outcome;
        }
        self.name_evidence.push(NameEvidence {
            from: han.to_string(),
            to: latin.to_string(),
            app: app.to_string(),
            seen_at: now,
        });
        self.mark_dirty();
        outcome.pending.push(change);
        outcome
    }
}
