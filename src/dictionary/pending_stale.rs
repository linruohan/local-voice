use super::{unix_secs, Dictionary, Pending, AUTO_RULE_TTL_SECS, PENDING_TTL_SECS};

impl Dictionary {
    /// Automatic variants unused for 180 days drop back to candidates.
    pub fn demote_stale_auto_rules(&mut self) {
        let now = unix_secs();
        let mut demoted = Vec::new();
        for entry in &mut self.entries {
            if !entry.auto || entry.variants.is_empty() {
                continue;
            }
            let active = entry.last_used.max(entry.confirmed_at);
            if active == 0 || now.saturating_sub(active) <= AUTO_RULE_TTL_SECS {
                continue;
            }
            for variant in entry.variants.drain(..) {
                demoted.push(Pending {
                    from: variant,
                    to: entry.term.clone(),
                    seen: 1,
                    seen_at: now,
                });
            }
            entry.confirmed_at = 0;
        }
        if demoted.is_empty() {
            return;
        }
        for item in demoted {
            if !self.pending.iter().any(|known| {
                known.from.eq_ignore_ascii_case(&item.from)
                    && known.to.eq_ignore_ascii_case(&item.to)
            }) {
                self.pending.push(item);
            }
        }
        self.mark_dirty();
    }

    /// Drop first-sight corrections that have not been seen again for 30 days.
    pub fn prune_stale_pending(&mut self) {
        let now = unix_secs();
        let before = self.pending.len();
        self.pending.retain(|item| {
            item.seen_at == 0 || now.saturating_sub(item.seen_at) <= PENDING_TTL_SECS
        });
        if self.pending.len() != before {
            self.mark_dirty();
        }
    }
}
