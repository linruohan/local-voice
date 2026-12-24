//! Spoken templates. Only the dedicated snippet key may expand a trigger.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Snippet {
    pub trigger: String,
    pub body: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SnippetBook {
    #[serde(default)]
    pub items: Vec<Snippet>,
}

impl SnippetBook {
    pub fn path_in(home: &Path) -> PathBuf {
        home.join("snippets.json")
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

    pub fn add(&mut self, trigger: &str, body: &str) -> bool {
        let trigger = trigger.trim();
        let body = body.trim();
        if trigger.is_empty() || body.is_empty() {
            return false;
        }
        if body.chars().any(|ch| ch.is_control() && ch != '\n') {
            return false;
        }
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|item| normalize(&item.trigger) == normalize(trigger))
        {
            existing.trigger = trigger.to_string();
            existing.body = body.to_string();
            return true;
        }
        self.items.push(Snippet {
            trigger: trigger.to_string(),
            body: body.to_string(),
        });
        true
    }

    pub fn remove(&mut self, trigger: &str) -> bool {
        let key = normalize(trigger);
        let before = self.items.len();
        self.items.retain(|item| normalize(&item.trigger) != key);
        self.items.len() != before
    }

    /// Whole-utterance match after stripping punctuation and spaces.
    pub fn expand(&self, spoken: &str) -> Option<String> {
        let spoken = normalize(spoken);
        if spoken.is_empty() {
            return None;
        }
        self.items
            .iter()
            .find(|item| normalize(&item.trigger) == spoken)
            .map(|item| item.body.clone())
    }
}

pub fn normalize(text: &str) -> String {
    text.chars()
        .map(fold_width)
        .filter(|ch| ch.is_alphanumeric() || is_cjk(*ch))
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

fn fold_width(ch: char) -> char {
    if ('\u{FF01}'..='\u{FF5E}').contains(&ch) {
        char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch)
    } else if ch == '\u{3000}' {
        ' '
    } else {
        ch
    }
}

fn is_cjk(ch: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_only_the_whole_trigger() {
        let mut book = SnippetBook::default();
        assert!(book.add("插入日报模板", "今日完成：\n待办："));
        assert_eq!(
            book.expand("插入日报模板。").as_deref(),
            Some("今日完成：\n待办：")
        );
        assert!(book.expand("请插入日报模板").is_none());
        assert!(book.expand("今天天气不错").is_none());
    }

    #[test]
    fn fullwidth_triggers_match_and_controls_are_rejected() {
        let mut book = SnippetBook::default();
        assert!(book.add("插入ＨＴＭＬ", "页面模板"));
        assert_eq!(book.expand("插入HTML。").as_deref(), Some("页面模板"));
        assert!(!book.add("坏模板", "第一行\u{0007}第二行"));
        assert!(book.add("多行", "第一行\n第二行"));
    }
}
