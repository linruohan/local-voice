//! Exact text replacements, kept apart from dictionary learning.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiteralRule {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LiteralBook {
    #[serde(default)]
    pub rules: Vec<LiteralRule>,
}

impl LiteralBook {
    pub fn path_in(home: &Path) -> PathBuf {
        home.join("literals.json")
    }

    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        crate::fsutil::write_atomic(path, text)
            .with_context(|| format!("cannot write {}", path.display()))
    }

    pub fn pairs(&self) -> Vec<(String, String)> {
        self.rules
            .iter()
            .map(|rule| (rule.from.clone(), rule.to.clone()))
            .collect()
    }

    pub fn add(&mut self, from: &str, to: &str) -> bool {
        let from = from.trim();
        let to = to.trim();
        if from.is_empty() || from.chars().any(char::is_control) {
            return false;
        }
        if to.chars().any(char::is_control) {
            return false;
        }
        if let Some(rule) = self.rules.iter_mut().find(|rule| rule.from == from) {
            rule.to = to.to_string();
            return true;
        }
        self.rules.push(LiteralRule {
            from: from.to_string(),
            to: to.to_string(),
        });
        true
    }

    pub fn remove(&mut self, from: &str) -> bool {
        let before = self.rules.len();
        self.rules.retain(|rule| rule.from != from.trim());
        self.rules.len() != before
    }
}

/// Replace the longest matching source first and keep every typed space.
pub fn apply(text: &str, rules: &[(String, String)]) -> String {
    if text.is_empty() || rules.is_empty() {
        return text.to_string();
    }
    let mut ordered: Vec<&(String, String)> =
        rules.iter().filter(|(from, _)| !from.is_empty()).collect();
    ordered.sort_by(|left, right| right.0.len().cmp(&left.0.len()));
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if let Some((from, to)) = ordered.iter().find(|(from, _)| rest.starts_with(from)) {
            out.push_str(to);
            rest = &rest[from.len()..];
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_literal_wins_and_spaces_stay() {
        let rules = vec![
            ("百分号".to_string(), "%".to_string()),
            ("百分之".to_string(), "%".to_string()),
        ];
        assert_eq!(apply("完成了百分之十六", &rules), "完成了%十六");
        assert_eq!(
            apply("A 杠 B", &[(" 杠 ".to_string(), "-".to_string())]),
            "A-B"
        );
    }
}
