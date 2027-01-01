use super::{has_ascii_letter, spelled_run, trailing_open};

/// Whether a correction only joins letters the model spelled one by one.
pub fn abbreviation_pair(original: &str, replacement: &str) -> bool {
    let original = original.trim();
    let replacement = replacement.trim();
    if original.is_empty() || replacement.is_empty() {
        return false;
    }
    if !replacement.chars().all(|ch| ch.is_ascii_alphabetic()) || replacement.chars().count() < 2 {
        return false;
    }
    let mut letters = Vec::new();
    let mut saw_space = false;
    let mut prev_letter = false;
    for ch in original.chars() {
        if ch.is_ascii_alphabetic() {
            if prev_letter {
                return false;
            }
            letters.push(ch);
            prev_letter = true;
        } else if ch == ' ' || ch == '\t' {
            saw_space = true;
            prev_letter = false;
        } else {
            return false;
        }
    }
    if !saw_space || letters.len() < 2 {
        return false;
    }
    let joined: String = letters.into_iter().collect();
    joined.eq_ignore_ascii_case(replacement)
}

/// Join leftover spaced capitals such as `X Y Z` into `XYZ`.
pub fn join_spaced_uppercase(text: &str) -> String {
    join_spaced_uppercase_stage(text, true)
}

pub fn join_spaced_uppercase_preview(text: &str) -> String {
    join_spaced_uppercase_stage(text, false)
}

fn join_spaced_uppercase_stage(text: &str, final_text: bool) -> String {
    if !has_ascii_letter(text) || !text.bytes().any(|b| b == b' ' || b == b'\t') {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < chars.len() {
        if let Some((end, letters)) = spelled_run(&chars, index) {
            if letters.iter().all(|ch| ch.is_ascii_uppercase()) {
                if !final_text && trailing_open(&chars, end) {
                    out.extend(chars[index..end].iter());
                } else {
                    for letter in letters {
                        out.push(letter);
                    }
                }
                index = end;
                continue;
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}
