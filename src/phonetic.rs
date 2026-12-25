//! Near-sound recall for dictionary aliases and a small built-in glossary.
//! Matches only suggest a term or offer it as a hotword. They do not rewrite.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Common tech terms and the Chinese spellings speech models often emit.
pub const BUILTIN_GLOSSARY: &[(&str, &[&str])] = &[
    ("Redis", &["瑞迪斯", "瑞迪思", "雷迪斯"]),
    ("GitHub", &["吉特哈布"]),
    ("Docker", &["道客", "多克"]),
    ("Kubernetes", &["库伯内提斯", "库伯耐提斯"]),
    ("Python", &["派森", "派松"]),
    ("Linux", &["利纳克斯", "里纳克斯"]),
    ("Nginx", &["恩静克斯", "恩金克斯"]),
    ("Claude", &["克劳德", "克劳帝"]),
    ("Gemini", &["杰米尼", "吉米尼"]),
    ("Android", &["安卓"]),
    ("Windows", &["温都斯", "温豆丝"]),
];

fn pinyin_table() -> &'static HashMap<u32, &'static str> {
    static TABLE: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut map = HashMap::new();
        for entry in crate::pinyin_table::PINYIN_DATA.split(';') {
            if let Some((code, reading)) = entry.split_once(':') {
                if let Ok(point) = u32::from_str_radix(code, 16) {
                    map.insert(point, reading);
                }
            }
        }
        map
    })
}

fn is_han(ch: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&ch)
}

/// Toneless pinyin syllables for Han text. Non-Han characters stay grouped.
pub fn syllables(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut run = String::new();
    for ch in text.chars().flat_map(char::to_lowercase) {
        if let Some(reading) = pinyin_table().get(&(ch as u32)).copied() {
            if !run.is_empty() {
                tokens.push(std::mem::take(&mut run));
            }
            tokens.push(reading.to_string());
        } else if ch.is_whitespace() {
            if !run.is_empty() {
                tokens.push(std::mem::take(&mut run));
            }
        } else {
            run.push(ch);
        }
    }
    if !run.is_empty() {
        tokens.push(run);
    }
    tokens
}

pub fn reading(text: &str) -> String {
    syllables(text).concat()
}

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

pub fn builtin_hotwords() -> Vec<String> {
    let mut words = Vec::new();
    for (term, aliases) in BUILTIN_GLOSSARY {
        words.push((*term).to_string());
        for alias in *aliases {
            let alias = alias.trim();
            if alias.chars().count() > 1 {
                words.push(alias.to_string());
            }
        }
    }
    words
}

pub fn builtin_pairs() -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for (term, aliases) in BUILTIN_GLOSSARY {
        for alias in *aliases {
            let alias = alias.trim();
            if alias.chars().count() > 1 {
                pairs.push((alias.to_string(), (*term).to_string()));
            }
        }
    }
    pairs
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
mod tests {
    use super::*;

    #[test]
    fn unseen_homophone_recalls_the_learned_term() {
        assert_eq!(reading("瑞迪斯"), reading("瑞迪思"));
        assert!(same_sound("瑞迪斯", "瑞迪思"));
        let hits = recall(
            "请打开瑞迪思",
            &[("瑞迪斯".to_string(), "Redis".to_string())],
            3,
        );
        assert_eq!(hits, vec![("瑞迪思".to_string(), "Redis".to_string())]);
    }

    #[test]
    fn ordinary_words_stay_unmatched() {
        let hits = recall(
            "今天天气不错",
            &[("瑞迪斯".to_string(), "Redis".to_string())],
            3,
        );
        assert!(hits.is_empty());
    }
}
