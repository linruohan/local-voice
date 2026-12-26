use local_voice::dictionary::Change;

use super::super::MAX_HISTORY_CHARS;

pub(crate) fn file_stamp(path: &std::path::Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    Some((modified, meta.len()))
}

/// Append one recognized sentence to a history buffer, keeping it within
/// `MAX_HISTORY_CHARS` so the learning diff and the UI stay fast.
pub(crate) fn append_history(buffer: &mut String, text: &str) {
    if buffer.is_empty() {
        *buffer = text.to_string();
    } else {
        buffer.push('\n');
        buffer.push_str(text);
    }
    truncate_history(buffer);
}

pub(crate) fn truncate_history(buffer: &mut String) {
    let count = buffer.chars().count();
    if count <= MAX_HISTORY_CHARS {
        return;
    }
    let mut trimmed: String = buffer.chars().skip(count - MAX_HISTORY_CHARS).collect();
    // Restart at the next line so the tail does not begin mid-sentence.
    if let Some(position) = trimmed.find('\n') {
        trimmed = trimmed[position + 1..].to_string();
    }
    *buffer = trimmed;
}

pub(crate) fn summarize_changes(changes: &[Change]) -> String {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    for change in changes {
        let key = (change.from.as_str(), change.to.as_str());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        parts.push(format!("{}→{}", change.from, change.to));
    }
    parts.join("，")
}
