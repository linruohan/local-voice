use std::collections::HashMap;
use std::sync::OnceLock;

pub(super) fn pinyin_table() -> &'static HashMap<u32, &'static str> {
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

pub(super) fn is_han(ch: char) -> bool {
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
