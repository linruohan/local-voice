use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub term: String,
    #[serde(default)]
    pub variants: Vec<String>,
    #[serde(default)]
    pub hits: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dictionary {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default = "default_true")]
    pub auto_learn: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_version() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

impl Default for Dictionary {
    fn default() -> Self {
        Self {
            version: 1,
            entries: Vec::new(),
            auto_learn: true,
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub from: String,
    pub to: String,
}

impl Dictionary {
    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let text = serde_json::to_string_pretty(self)?;
        fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))?;
        Ok(())
    }

    pub fn path_in(home: &Path) -> PathBuf {
        home.join("dictionary.json")
    }

    pub fn term(&self, term: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.term == term)
    }

    pub fn add_term(&mut self, term: &str) -> bool {
        let term = term.trim();
        if term.is_empty() || self.term(term).is_some() {
            return false;
        }
        self.entries.push(Entry {
            term: term.to_string(),
            variants: Vec::new(),
            hits: 0,
        });
        true
    }

    pub fn add_variant(&mut self, term: &str, variant: &str) -> bool {
        let term = term.trim();
        let variant = variant.trim();
        if term.is_empty() || variant.is_empty() || term == variant {
            return false;
        }
        if self.term(term).is_none() {
            self.add_term(term);
        }
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.term == term) else {
            return false;
        };
        if entry.variants.iter().any(|known| known == variant) {
            return false;
        }
        entry.variants.push(variant.to_string());
        true
    }

    pub fn remove(&mut self, term: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.term != term);
        self.entries.len() != before
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn variant_count(&self) -> usize {
        self.entries.iter().map(|entry| entry.variants.len()).sum()
    }

    pub fn correct(&self, text: &str) -> String {
        self.correct_counted(text).0
    }

    pub fn correct_counted(&self, text: &str) -> (String, usize) {
        if !self.enabled || text.is_empty() {
            return (text.to_string(), 0);
        }

        let mut pairs: Vec<(&str, &str)> = Vec::new();
        for entry in &self.entries {
            for variant in &entry.variants {
                if !variant.is_empty() && variant != &entry.term {
                    pairs.push((variant.as_str(), entry.term.as_str()));
                }
            }
        }
        if pairs.is_empty() {
            return (text.to_string(), 0);
        }
        pairs.sort_by(|left, right| right.0.chars().count().cmp(&left.0.chars().count()));

        let source: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut replacements = 0usize;
        let mut index = 0usize;

        while index < source.len() {
            let mut matched = false;
            for (variant, term) in &pairs {
                let pattern: Vec<char> = variant.chars().collect();
                if pattern.is_empty() || index + pattern.len() > source.len() {
                    continue;
                }
                let matches = source[index..index + pattern.len()]
                    .iter()
                    .zip(pattern.iter())
                    .all(|(left, right)| left.eq_ignore_ascii_case(right));
                if !matches {
                    continue;
                }
                if variant.is_ascii()
                    && (is_word_char(before(&source, index))
                        || is_word_char(source.get(index + pattern.len()).copied()))
                {
                    continue;
                }
                out.push_str(term);
                index += pattern.len();
                replacements += 1;
                matched = true;
                break;
            }
            if !matched {
                out.push(source[index]);
                index += 1;
            }
        }

        (out, replacements)
    }

    pub fn learn(&mut self, heard: &str, corrected: &str) -> Vec<Change> {
        let heard = heard.trim();
        let corrected = corrected.trim();
        if heard.is_empty() || corrected.is_empty() || heard == corrected {
            return Vec::new();
        }

        let changes = diff_changes(heard, corrected);
        let mut applied = Vec::new();
        for change in changes {
            if !is_learnable(&change) {
                continue;
            }
            if self.add_variant(&change.to, &change.from) {
                if let Some(entry) = self
                    .entries
                    .iter_mut()
                    .find(|entry| entry.term == change.to)
                {
                    entry.hits += 1;
                }
                applied.push(change);
            }
        }
        applied
    }
}

fn before(source: &[char], index: usize) -> Option<char> {
    if index == 0 {
        None
    } else {
        source.get(index - 1).copied()
    }
}

fn is_word_char(value: Option<char>) -> bool {
    value
        .map(|ch| ch.is_alphanumeric() || ch == '_')
        .unwrap_or(false)
}

fn is_learnable(change: &Change) -> bool {
    let from: Vec<char> = change.from.chars().collect();
    let to: Vec<char> = change.to.chars().collect();
    if from.is_empty() || to.is_empty() {
        return false;
    }
    if from.len() > 12 || to.len() > 16 {
        return false;
    }
    if change.from == change.to {
        return false;
    }
    if change.to.contains(&change.from) || change.from.contains(&change.to) {
        return false;
    }
    let informative = |value: &[char]| value.iter().any(|ch| ch.is_alphanumeric() || is_cjk(*ch));
    informative(&from) && informative(&to)
}

fn is_cjk(value: char) -> bool {
    matches!(value as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF
    )
}

fn diff_changes(heard: &str, corrected: &str) -> Vec<Change> {
    let left: Vec<char> = heard.chars().collect();
    let right: Vec<char> = corrected.chars().collect();
    let rows = left.len() + 1;
    let cols = right.len() + 1;

    let mut table = vec![0u32; rows * cols];
    for i in (0..left.len()).rev() {
        for j in (0..right.len()).rev() {
            table[i * cols + j] = if left[i] == right[j] {
                table[(i + 1) * cols + j + 1] + 1
            } else {
                table[(i + 1) * cols + j].max(table[i * cols + j + 1])
            };
        }
    }

    #[derive(PartialEq)]
    enum Op {
        Same,
        Delete,
        Insert,
    }

    let mut ops: Vec<(Op, char)> = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < left.len() && j < right.len() {
        if left[i] == right[j] {
            ops.push((Op::Same, left[i]));
            i += 1;
            j += 1;
        } else if table[(i + 1) * cols + j] >= table[i * cols + j + 1] {
            ops.push((Op::Delete, left[i]));
            i += 1;
        } else {
            ops.push((Op::Insert, right[j]));
            j += 1;
        }
    }
    while i < left.len() {
        ops.push((Op::Delete, left[i]));
        i += 1;
    }
    while j < right.len() {
        ops.push((Op::Insert, right[j]));
        j += 1;
    }

    let mut changes = Vec::new();
    let mut cursor = 0usize;
    while cursor < ops.len() {
        if ops[cursor].0 == Op::Same {
            cursor += 1;
            continue;
        }
        let mut deleted = String::new();
        let mut inserted = String::new();
        while cursor < ops.len() && ops[cursor].0 != Op::Same {
            match ops[cursor].0 {
                Op::Delete => deleted.push(ops[cursor].1),
                Op::Insert => inserted.push(ops[cursor].1),
                Op::Same => {}
            }
            cursor += 1;
        }
        if !deleted.is_empty() && !inserted.is_empty() {
            let from = deleted.trim();
            let to = inserted.trim();
            if !from.is_empty() && !to.is_empty() {
                changes.push(Change {
                    from: from.to_string(),
                    to: to.to_string(),
                });
            }
        }
    }

    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_a_homophone_replacement() {
        let mut dictionary = Dictionary::default();
        let changes = dictionary.learn("把这个杰森存一下", "把这个 JSON 存一下");
        assert_eq!(
            changes,
            vec![Change {
                from: "杰森".to_string(),
                to: "JSON".to_string()
            }]
        );
        assert_eq!(dictionary.correct("再把这个杰森拿来"), "再把这个JSON拿来");
    }

    #[test]
    fn applies_longest_variant_and_respects_word_boundaries() {
        let mut dictionary = Dictionary::default();
        dictionary.add_variant("Kubernetes", "库伯内提斯");
        dictionary.add_variant("JSON", "杰森");
        dictionary.add_variant("JSON", "json");
        assert_eq!(dictionary.correct("库伯内提斯和杰森"), "Kubernetes和JSON");
        assert_eq!(dictionary.correct("jsonx 不动"), "jsonx 不动");
        assert_eq!(dictionary.correct("用 json 吧"), "用 JSON 吧");
    }

    #[test]
    fn ignores_noise_and_duplicates() {
        let mut dictionary = Dictionary::default();
        assert!(dictionary.learn("一样的话", "一样的话").is_empty());
        assert!(dictionary.add_variant("A", "A") == false);
        assert!(dictionary.add_variant("OpenAI", "欧朋"));
        assert!(!dictionary.add_variant("OpenAI", "欧朋"));
        assert_eq!(dictionary.variant_count(), 1);
    }

    #[test]
    fn disabled_dictionary_passes_text_through() {
        let mut dictionary = Dictionary::default();
        dictionary.add_variant("Rust", "拉斯特");
        dictionary.enabled = false;
        assert_eq!(dictionary.correct("拉斯特很好"), "拉斯特很好");
    }
}
