/// Prefix and suffix lengths plus hashes around the just-typed span.
#[derive(Debug, Clone)]
pub struct SpanPrint {
    prefix_len: usize,
    suffix_len: usize,
    prefix_hash: u64,
    suffix_hash: u64,
    spoken: String,
}

impl SpanPrint {
    pub fn capture(before: &str, spoken: &str) -> Option<Self> {
        let spoken = spoken.trim();
        if spoken.is_empty() || before.matches(spoken).count() != 1 {
            return None;
        }
        let at = before.rfind(spoken)?;
        let prefix = &before[..at];
        let suffix = &before[at + spoken.len()..];
        Some(Self {
            prefix_len: prefix.len(),
            suffix_len: suffix.len(),
            prefix_hash: fingerprint(prefix),
            suffix_hash: fingerprint(suffix),
            spoken: spoken.to_string(),
        })
    }

    pub fn extract(&self, after: &str) -> Option<String> {
        if after.len() < self.prefix_len + self.suffix_len {
            return None;
        }
        let prefix = after.get(..self.prefix_len)?;
        let suffix = after.get(after.len() - self.suffix_len..)?;
        if fingerprint(prefix) != self.prefix_hash || fingerprint(suffix) != self.suffix_hash {
            return None;
        }
        let mid = after.get(self.prefix_len..after.len() - self.suffix_len)?;
        if mid == self.spoken || mid.trim().is_empty() {
            return None;
        }
        if mid.chars().count() > self.spoken.chars().count() + 24 {
            return None;
        }
        Some(mid.to_string())
    }
}

fn fingerprint(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// If only the just-typed span changed, return the edited span.
pub fn replaced_span(before: &str, after: &str, spoken: &str) -> Option<String> {
    if before == after {
        return None;
    }
    SpanPrint::capture(before, spoken)?.extract(after)
}
