/// Wait until the same field edit is seen twice, at least 500 ms apart.
#[derive(Debug, Default)]
pub struct StableEdit {
    candidate: String,
    since: Option<std::time::Instant>,
}

impl StableEdit {
    pub fn ready(&mut self, original: &str, observed: &str, now: std::time::Instant) -> bool {
        if observed == original || observed.is_empty() {
            self.candidate.clear();
            self.since = None;
            false
        } else if self.candidate != observed {
            self.candidate = observed.to_string();
            self.since = Some(now);
            false
        } else if self.since.is_some_and(|start| {
            now.saturating_duration_since(start) >= std::time::Duration::from_millis(500)
        }) {
            self.since = None;
            true
        } else {
            false
        }
    }
}
