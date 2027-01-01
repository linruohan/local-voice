//! Join letters the streaming model spelled one by one.
//!
//! Chinese CJK vocabularies emit `H T M L` as separate tokens. Hotwords can
//! stop some of that; this pass is the net for whatever still arrives split.

mod glossary;
use glossary::cached_table;
pub use glossary::hotwords;

fn is_letter(ch: char) -> bool {
    ch.is_ascii_alphabetic()
}

fn is_word_char(ch: Option<char>) -> bool {
    ch.map(|value| value.is_ascii_alphanumeric() || value == '_')
        .unwrap_or(false)
}

/// Join spaced single letters. `mode` is `off`, `known` or `always`.
pub fn join(text: &str, mode: &str, extra: &[String]) -> String {
    join_stage(text, mode, extra, true)
}

/// Live drafts keep a trailing spelled run open, because the next partial
/// may still add letters (`M A` → `M A S`).
pub fn join_preview(text: &str, mode: &str, extra: &[String]) -> String {
    join_stage(text, mode, extra, false)
}

fn join_stage(text: &str, mode: &str, extra: &[String], final_text: bool) -> String {
    if text.is_empty() || mode == "off" || !has_ascii_letter(text) {
        return text.to_string();
    }
    let table = cached_table(extra);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < chars.len() {
        if let Some((end, letters)) = spelled_run(&chars, index) {
            if !final_text && trailing_open(&chars, end) {
                out.extend(chars[index..end].iter());
                index = end;
                continue;
            }
            let joined: String = letters.iter().collect();
            let key = joined.to_ascii_lowercase();
            let replacement = if mode == "always" {
                Some(joined)
            } else {
                table.get(&key).cloned()
            };
            if let Some(value) = replacement {
                out.push_str(&value);
            } else {
                out.extend(chars[index..end].iter());
            }
            index = end;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

pub(super) fn has_ascii_letter(text: &str) -> bool {
    text.bytes().any(|byte| byte.is_ascii_alphabetic())
}

pub(super) fn trailing_open(chars: &[char], end: usize) -> bool {
    chars[end..].iter().all(|ch| ch.is_whitespace())
}

pub(super) fn spelled_run(chars: &[char], start: usize) -> Option<(usize, Vec<char>)> {
    if !is_letter(chars[start]) {
        return None;
    }
    if is_word_char(if start == 0 {
        None
    } else {
        Some(chars[start - 1])
    }) {
        return None;
    }
    let mut letters = vec![chars[start]];
    let mut index = start + 1;
    loop {
        let mut cursor = index;
        let mut spaces = 0usize;
        while cursor < chars.len() && (chars[cursor] == ' ' || chars[cursor] == '\t') {
            spaces += 1;
            cursor += 1;
        }
        if spaces == 0 || cursor >= chars.len() || !is_letter(chars[cursor]) {
            break;
        }
        // A following letter+digit/underscore is a word, not another spelled letter.
        let after = chars.get(cursor + 1).copied();
        if after
            .map(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            .unwrap_or(false)
        {
            break;
        }
        letters.push(chars[cursor]);
        index = cursor + 1;
    }
    if letters.len() < 2 {
        return None;
    }
    if is_word_char(chars.get(index).copied()) {
        return None;
    }
    Some((index, letters))
}

mod case;
pub use case::{abbreviation_pair, join_spaced_uppercase, join_spaced_uppercase_preview};

#[cfg(test)]
mod tests;
