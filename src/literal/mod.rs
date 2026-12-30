//! Exact text replacements, kept apart from dictionary learning.

use std::cell::RefCell;
use std::collections::HashMap;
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
        let mut pairs: Vec<(String, String)> = self
            .rules
            .iter()
            .map(|rule| (rule.from.clone(), rule.to.clone()))
            .collect();
        pairs.sort_by_key(|pair| std::cmp::Reverse(pair.0.len()));
        pairs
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

thread_local! {
    /// Last rule set seen on this thread, with its sources ordered longest
    /// first and grouped by first character. Polish runs on every partial and
    /// final, so the ordering and the first-character lookup are built once
    /// per rule set instead of once per call.
    static INDEX: RefCell<Option<LiteralIndex>> = const { RefCell::new(None) };
}

struct LiteralIndex {
    rules: Vec<(String, String)>,
    /// Indices into `rules`, longest source first, grouped by first character.
    starts: HashMap<char, Vec<usize>>,
}

impl LiteralIndex {
    fn new(rules: &[(String, String)]) -> Self {
        let mut order: Vec<usize> = (0..rules.len())
            .filter(|&index| !rules[index].0.is_empty())
            .collect();
        order.sort_by_key(|&index| std::cmp::Reverse(rules[index].0.len()));
        let mut starts: HashMap<char, Vec<usize>> = HashMap::new();
        for index in order {
            let first = rules[index].0.chars().next().unwrap();
            starts.entry(first).or_default().push(index);
        }
        Self {
            rules: rules.to_vec(),
            starts,
        }
    }

    fn apply(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while !rest.is_empty() {
            let ch = rest.chars().next().unwrap();
            let matched = self.starts.get(&ch).and_then(|candidates| {
                candidates.iter().find_map(|&index| {
                    let (from, to) = &self.rules[index];
                    rest.starts_with(from.as_str()).then_some((from, to))
                })
            });
            if let Some((from, to)) = matched {
                out.push_str(to);
                rest = &rest[from.len()..];
            } else {
                out.push(ch);
                rest = &rest[ch.len_utf8()..];
            }
        }
        out
    }
}

/// Replace the longest matching source first and keep every typed space.
pub fn apply(text: &str, rules: &[(String, String)]) -> String {
    if text.is_empty() || rules.is_empty() {
        return text.to_string();
    }
    INDEX.with(|slot| {
        let mut slot = slot.borrow_mut();
        let stale = match slot.as_ref() {
            Some(index) => index.rules != rules,
            None => true,
        };
        if stale {
            *slot = Some(LiteralIndex::new(rules));
        }
        match slot.as_ref() {
            Some(index) => index.apply(text),
            None => text.to_string(),
        }
    })
}

#[cfg(test)]
mod tests;
