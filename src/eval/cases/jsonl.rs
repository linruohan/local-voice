use crate::dictionary::Dictionary;
use crate::rewrite::{self, PolishOptions};

use super::super::Case;

pub fn eval_cases_path(home: &std::path::Path) -> std::path::PathBuf {
    home.join("eval_cases.jsonl")
}

/// Load correction pairs from jsonl and turn them into polish cases.
pub fn load_eval_cases(path: &std::path::Path) -> std::io::Result<Vec<Case>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut cases = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let value: serde_json::Value = serde_json::from_str(line).map_err(|error| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("eval_cases.jsonl 第 {} 行无法解析：{error}", index + 1),
            )
        })?;
        if let Some(case) = case_from_eval_value(&value) {
            cases.push(case);
        }
    }
    Ok(cases)
}

/// Keep jsonl pairs that the live dictionary can already rewrite, plus undo negatives.
pub fn retain_live_eval_cases(cases: Vec<Case>, dictionary: &Dictionary) -> Vec<Case> {
    cases
        .into_iter()
        .filter(|case| {
            if case.negative {
                return true;
            }
            if case.raw == case.expected {
                return true;
            }
            dictionary.correct(&case.raw) == case.expected
                || rewrite::polish(&case.raw, dictionary, &PolishOptions::default())
                    == case.expected
        })
        .collect()
}

fn case_from_eval_value(value: &serde_json::Value) -> Option<Case> {
    if let (Some(raw), Some(expected)) = (
        value.get("raw").and_then(|item| item.as_str()),
        value.get("expected").and_then(|item| item.as_str()),
    ) {
        return Some(Case {
            raw: raw.to_string(),
            expected: expected.to_string(),
            negative: value
                .get("negative")
                .and_then(|item| item.as_bool())
                .unwrap_or(false),
            speech_repair: false,
            remove_fillers: false,
        });
    }
    if let (Some(raw), Some(expected)) = (
        value.get("raw_text").and_then(|item| item.as_str()),
        value.get("edited_text").and_then(|item| item.as_str()),
    ) {
        return Some(Case {
            raw: raw.to_string(),
            expected: expected.to_string(),
            negative: raw == expected,
            speech_repair: false,
            remove_fillers: false,
        });
    }
    let from = value.get("from").and_then(|item| item.as_str())?;
    let to = value.get("to").and_then(|item| item.as_str())?;
    if !eval_pair_ok(from, to) {
        return None;
    }
    let undone = value
        .get("undone")
        .and_then(|item| item.as_bool())
        .unwrap_or(false);
    Some(Case {
        raw: from.to_string(),
        expected: if undone {
            from.to_string()
        } else {
            to.to_string()
        },
        negative: undone,
        speech_repair: false,
        remove_fillers: false,
    })
}

pub fn eval_pair_ok(from: &str, to: &str) -> bool {
    fn ok(value: &str) -> bool {
        let count = value.chars().count();
        (2..=24).contains(&count)
            && value
                .chars()
                .all(|ch| ch.is_alphanumeric() || ('\u{3400}'..='\u{9fff}').contains(&ch))
    }
    from != to && ok(from) && ok(to)
}
