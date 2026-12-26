use super::{Dictionary, Entry, IGNORE_HOTWORD_LIMIT};

impl Dictionary {
    /// Suggestions for a selected wrong spelling.
    pub fn suggest(&self, wrong: &str, nearby: &str, limit: usize) -> Vec<String> {
        let wrong = wrong.trim();
        let mut picked = Vec::new();
        let push = |picked: &mut Vec<String>, value: &str| {
            if value.is_empty() || picked.iter().any(|item| item == value) {
                return;
            }
            picked.push(value.to_string());
        };
        for entry in &self.entries {
            if entry.ignored >= IGNORE_HOTWORD_LIMIT {
                continue;
            }
            let hit = entry
                .variants
                .iter()
                .chain(entry.aliases.iter())
                .any(|item| item.trim().eq_ignore_ascii_case(wrong));
            if hit {
                push(&mut picked, &entry.term);
            }
        }
        for pending in &self.pending {
            if pending.from.eq_ignore_ascii_case(wrong) {
                push(&mut picked, &pending.to);
            }
        }
        for (alias, term) in self.sound_pairs() {
            if crate::phonetic::near_sound(wrong, &alias) {
                if self
                    .term(&term)
                    .is_some_and(|entry| entry.ignored >= IGNORE_HOTWORD_LIMIT)
                {
                    continue;
                }
                push(&mut picked, &term);
            }
        }
        let mut nearby_terms: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| {
                entry.term != wrong
                    && nearby.contains(&entry.term)
                    && entry.ignored < IGNORE_HOTWORD_LIMIT
            })
            .collect();
        nearby_terms.sort_by_key(|entry| (entry.ignored, std::cmp::Reverse(entry.hits)));
        for entry in nearby_terms {
            push(&mut picked, &entry.term);
            if picked.len() >= limit {
                break;
            }
        }
        picked.truncate(limit);
        picked
    }
}
