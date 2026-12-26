//! Near-sound recall for dictionary aliases and a small built-in glossary.
//! Matches only suggest a term or offer it as a hotword. They do not rewrite.

mod glossary;
pub use glossary::{builtin_hotwords, builtin_pairs, BUILTIN_GLOSSARY};

mod reading;
use reading::is_han;
pub use reading::{reading, syllables};

pub fn same_sound(left: &str, right: &str) -> bool {
    let left = left.trim();
    let right = right.trim();
    if left.is_empty() || right.is_empty() || left == right {
        return false;
    }
    if left.chars().count() != right.chars().count() {
        return false;
    }
    let left_reading = reading(left);
    let right_reading = reading(right);
    !left_reading.is_empty() && left_reading == right_reading
}

pub fn near_sound(left: &str, right: &str) -> bool {
    if same_sound(left, right) {
        return true;
    }
    let left = left.trim();
    let right = right.trim();
    if left.chars().count() < 2 || right.chars().count() < 2 {
        return false;
    }
    if left.chars().count().abs_diff(right.chars().count()) > 1 {
        return false;
    }
    let left_reading = reading(left);
    let right_reading = reading(right);
    if left_reading.is_empty() || right_reading.is_empty() {
        return false;
    }
    edit_distance(&left_reading, &right_reading) <= 1
}

/// Find unseen spellings in `text` that sound like a known alias.
pub fn recall(text: &str, pairs: &[(String, String)], limit: usize) -> Vec<(String, String)> {
    if text.is_empty() || pairs.is_empty() || limit == 0 {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut hits = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        if !is_han(chars[index]) {
            index += 1;
            continue;
        }
        let mut end = index;
        while end < chars.len() && is_han(chars[end]) {
            end += 1;
        }
        for len in (2..=6.min(end - index)).rev() {
            for start in index..=end - len {
                let span: String = chars[start..start + len].iter().collect();
                if pairs
                    .iter()
                    .any(|(alias, term)| alias == &span || term == &span)
                {
                    continue;
                }
                for (alias, term) in pairs {
                    if alias.chars().count() != len || term == &span {
                        continue;
                    }
                    if same_sound(&span, alias) && !hits.iter().any(|(wrong, _)| wrong == &span) {
                        hits.push((span.clone(), term.clone()));
                        if hits.len() >= limit {
                            return hits;
                        }
                    }
                }
            }
        }
        index = end;
    }
    hits
}

fn edit_distance(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let mut prev: Vec<usize> = (0..=right.len()).collect();
    let mut curr = vec![0; right.len() + 1];
    for (i, left_ch) in left.iter().enumerate() {
        curr[0] = i + 1;
        for (j, right_ch) in right.iter().enumerate() {
            let cost = usize::from(left_ch != right_ch);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[right.len()]
}

#[cfg(test)]
mod tests;
