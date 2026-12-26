use super::Dictionary;

impl Dictionary {
    pub fn find_tail_variant(&self, text: &str) -> Option<(String, String)> {
        if !self.enabled || text.is_empty() {
            return None;
        }
        let mut best: Option<(usize, String, String)> = None;
        for entry in &self.entries {
            for wrong in entry.variants.iter().chain(entry.aliases.iter()) {
                let wrong = wrong.trim();
                if wrong.chars().count() < 2 || wrong == entry.term {
                    continue;
                }
                if text.matches(wrong).count() != 1 {
                    continue;
                }
                let Some(index) = text.rfind(wrong) else {
                    continue;
                };
                let tail = &text[index..];
                if tail.encode_utf16().count() > 24 {
                    continue;
                }
                if best.as_ref().is_none_or(|(seen, _, _)| index >= *seen) {
                    best = Some((index, wrong.to_string(), entry.term.clone()));
                }
            }
        }
        if let Some((_, wrong, term)) = best {
            return Some((wrong, term));
        }
        crate::phonetic::recall(text, &self.sound_pairs(), 1)
            .into_iter()
            .next()
    }

    /// Term that already owns this variant or spelling, if any.
    pub fn variant_owner(&self, variant: &str) -> Option<&str> {
        let key = variant.trim();
        if key.is_empty() {
            return None;
        }
        self.entries.iter().find_map(|entry| {
            if entry.term.eq_ignore_ascii_case(key)
                || entry
                    .variants
                    .iter()
                    .any(|known| known.trim().eq_ignore_ascii_case(key))
            {
                Some(entry.term.as_str())
            } else {
                None
            }
        })
    }
}
