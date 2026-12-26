use super::Entry;

/// Variants are often typed several at a time ("杰森，jason"); these are the
/// separators accepted between them.
pub(in crate::dictionary) const VARIANT_SEPARATORS: [char; 6] = ['，', ',', '、', '；', ';', '.'];

pub(in crate::dictionary) fn split_variants(input: &str) -> Vec<String> {
    let has_separator = input.chars().any(|ch| VARIANT_SEPARATORS.contains(&ch));
    if !has_separator {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        // Keep surrounding spaces so ` 杠 ` can match flexible separators.
        if input != trimmed {
            return vec![input.to_string()];
        }
        return vec![trimmed.to_string()];
    }
    input
        .split(VARIANT_SEPARATORS)
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_string())
        .collect()
}

/// Maximum characters fed into the learning diff per side.
pub(in crate::dictionary) const LEARN_MAX_CHARS: usize = 1_200;
/// First-sight corrections expire if they are not seen again.
pub(in crate::dictionary) const PENDING_TTL_SECS: u64 = 30 * 24 * 60 * 60;
pub(in crate::dictionary) const AUTO_HOTWORD_TTL_SECS: u64 = 30 * 24 * 60 * 60;
pub(in crate::dictionary) const AUTO_RULE_TTL_SECS: u64 = 180 * 24 * 60 * 60;
pub(in crate::dictionary) const IGNORE_HOTWORD_LIMIT: u32 = 3;

pub(in crate::dictionary) fn hotword_live(entry: &Entry, now: u64) -> bool {
    if entry.ignored >= IGNORE_HOTWORD_LIMIT {
        return false;
    }
    if entry.auto
        && entry.last_used > 0
        && now.saturating_sub(entry.last_used) > AUTO_HOTWORD_TTL_SECS
    {
        return false;
    }
    true
}

pub(in crate::dictionary) fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub(in crate::dictionary) fn tail_chars(value: &str, max: usize) -> String {
    let count = value.chars().count();
    if count <= max {
        return value.to_string();
    }
    value.chars().skip(count - max).collect()
}

pub(in crate::dictionary) fn before(source: &[char], index: usize) -> Option<char> {
    if index == 0 {
        None
    } else {
        source.get(index - 1).copied()
    }
}

/// Only ASCII word characters count as word boundaries: CJK must not block a
/// replacement, because SenseVoice output glues English words directly to
/// Chinese text ("这是一个jason文件").
pub(in crate::dictionary) fn is_word_char(value: Option<char>) -> bool {
    value
        .map(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        .unwrap_or(false)
}

pub(in crate::dictionary) fn is_ascii_alnum(value: Option<char>) -> bool {
    value.map(|ch| ch.is_ascii_alphanumeric()).unwrap_or(false)
}

pub(in crate::dictionary) fn is_separator_term(term: &str) -> bool {
    !term.is_empty()
        && term
            .chars()
            .all(|ch| !ch.is_alphanumeric() && !is_cjk(ch) && !ch.is_whitespace())
}

pub(in crate::dictionary) fn is_cjk(value: char) -> bool {
    matches!(value as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF
    )
}
