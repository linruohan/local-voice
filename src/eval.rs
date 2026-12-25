//! Final-text comparison of original sentences against expected polish output.
//! Negative cases must keep their original wording.

use serde::{Deserialize, Serialize};

use crate::dictionary::Dictionary;
use crate::rewrite::{self, PolishOptions};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Case {
    pub raw: String,
    pub expected: String,
    #[serde(default)]
    pub negative: bool,
    #[serde(default)]
    pub speech_repair: bool,
    #[serde(default)]
    pub remove_fillers: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CaseResult {
    pub raw: String,
    pub expected: String,
    pub got: String,
    pub negative: bool,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub negatives: usize,
    pub false_rewrites: usize,
    pub cases: Vec<CaseResult>,
}

pub fn builtin_cases() -> Vec<Case> {
    vec![
        case("百分之七十六", "76%", false, false, false),
        case("三点开会", "3点开会。", false, false, false),
        case("H T M L 页面", "HTML 页面。", false, false, false),
        case(
            "明天开会，不对，后天开会。",
            "后天开会。",
            false,
            true,
            false,
        ),
        case(
            "明天开会，不对，明天9点开会。",
            "明天9点开会。",
            false,
            true,
            false,
        ),
        case("呃，今天开会", "今天开会。", false, false, true),
        case(
            "不要取消今天的会议。",
            "不要取消今天的会议。",
            true,
            true,
            false,
        ),
        case("周三不对称", "周三不对称。", true, true, false),
        case(
            "今天会议预算1000元，张三承担300元。",
            "今天会议预算1000元，张三承担300元。",
            true,
            true,
            false,
        ),
        case("千万小心", "千万小心。", true, false, false),
        case("万一失败", "万一失败。", true, false, false),
        case("那个文件还在桌上", "那个文件还在桌上。", true, false, true),
        case("就是说服他留下来", "就是说服他留下来。", true, false, true),
        case("请保留原文", "请保留原文。", true, true, false),
        case("瑞迪思服务", "瑞迪思服务。", true, false, false),
        case(
            "明天开会不对，后天开会。",
            "明天开会不对，后天开会。",
            true,
            false,
            false,
        ),
    ]
}

fn case(
    raw: &str,
    expected: &str,
    negative: bool,
    speech_repair: bool,
    remove_fillers: bool,
) -> Case {
    Case {
        raw: raw.to_string(),
        expected: expected.to_string(),
        negative,
        speech_repair,
        remove_fillers,
    }
}

pub fn run(cases: &[Case], dictionary: &Dictionary, base: &PolishOptions) -> Report {
    let mut results = Vec::with_capacity(cases.len());
    let mut passed = 0usize;
    let mut negatives = 0usize;
    let mut false_rewrites = 0usize;
    for case in cases {
        let mut options = base.clone();
        options.speech_repair = case.speech_repair;
        options.remove_fillers = case.remove_fillers;
        let got = rewrite::finish_sentence(
            &rewrite::polish(&case.raw, dictionary, &options),
            options.final_punctuation,
        );
        let ok = got == case.expected;
        if ok {
            passed += 1;
        }
        if case.negative {
            negatives += 1;
            if !ok {
                false_rewrites += 1;
            }
        }
        results.push(CaseResult {
            raw: case.raw.clone(),
            expected: case.expected.clone(),
            got,
            negative: case.negative,
            ok,
        });
    }
    Report {
        total: cases.len(),
        passed,
        failed: cases.len().saturating_sub(passed),
        negatives,
        false_rewrites,
        cases: results,
    }
}

/// Count how many listed terms appear in `text`. Latin terms need word edges.
pub fn term_hits(text: &str, terms: &[String]) -> usize {
    terms
        .iter()
        .filter(|term| contains_term(text, term))
        .count()
}

pub fn alphanumeric_changed(text: &str, baseline: &str) -> bool {
    fn letters(input: &str) -> impl Iterator<Item = char> + '_ {
        input
            .chars()
            .filter(|ch| ch.is_alphanumeric())
            .map(|ch| ch.to_ascii_lowercase())
    }
    letters(text).ne(letters(baseline))
}

fn contains_term(text: &str, term: &str) -> bool {
    if term.is_empty() {
        return false;
    }
    if !term.is_ascii() {
        return text.contains(term);
    }
    let folded = text.to_ascii_lowercase();
    let word = |ch: char| ch.is_ascii_alphanumeric() || ch == '_' || ch == '\'';
    folded
        .match_indices(&term.to_ascii_lowercase())
        .any(|(index, matched)| {
            !folded[..index].chars().next_back().is_some_and(word)
                && !folded[index + matched.len()..]
                    .chars()
                    .next()
                    .is_some_and(word)
        })
}

#[derive(Debug, Clone, Serialize)]
pub struct HotwordArm {
    pub name: &'static str,
    pub target_hits: usize,
    pub distractor_hits: usize,
    pub changed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HotwordReport {
    pub arms: Vec<HotwordArm>,
}

pub fn hotword_report(
    none: &str,
    reference: &str,
    distractor: &str,
    targets: &[String],
    distractors: &[String],
) -> HotwordReport {
    HotwordReport {
        arms: vec![
            HotwordArm {
                name: "none",
                target_hits: term_hits(none, targets),
                distractor_hits: term_hits(none, distractors),
                changed: false,
            },
            HotwordArm {
                name: "reference",
                target_hits: term_hits(reference, targets),
                distractor_hits: term_hits(reference, distractors),
                changed: alphanumeric_changed(reference, none),
            },
            HotwordArm {
                name: "distractor",
                target_hits: term_hits(distractor, targets),
                distractor_hits: term_hits(distractor, distractors),
                changed: alphanumeric_changed(distractor, none),
            },
        ],
    }
}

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

pub fn append_eval_case(
    home: &std::path::Path,
    from: &str,
    to: &str,
    undone: bool,
) -> std::io::Result<()> {
    if !eval_pair_ok(from, to) {
        return Ok(());
    }
    use std::io::Write;
    let path = eval_cases_path(home);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let line = serde_json::json!({
        "from": from,
        "to": to,
        "undone": undone,
    });
    writeln!(file, "{line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_negatives_are_not_rewritten() {
        let report = run(
            &builtin_cases(),
            &Dictionary::default(),
            &PolishOptions::default(),
        );
        let failed: Vec<_> = report
            .cases
            .iter()
            .filter(|case| !case.ok)
            .map(|case| format!("{} => {} (expected {})", case.raw, case.got, case.expected))
            .collect();
        assert!(failed.is_empty(), "eval mismatches:\n{}", failed.join("\n"));
        assert_eq!(report.false_rewrites, 0);
        assert!(report.negatives >= 8);
    }

    #[test]
    fn hotword_counts_stay_numeric() {
        let targets = vec!["Monday".to_string(), "礼拜二".to_string()];
        let distractors = vec!["money".to_string()];
        let report = hotword_report(
            "see you monday",
            "see you Monday 礼拜二",
            "see you money",
            &targets,
            &distractors,
        );
        assert_eq!(report.arms[0].target_hits, 1);
        assert_eq!(report.arms[1].target_hits, 2);
        assert_eq!(report.arms[2].distractor_hits, 1);
        assert!(report.arms[1].changed);
        assert!(!contains_term("Mondays", "Monday"));
    }

    #[test]
    fn eval_pairs_keep_short_letter_words() {
        assert!(eval_pair_ok("杰森", "JSON"));
        assert!(!eval_pair_ok("a", "b"));
        assert!(!eval_pair_ok("请打开剑客模式。", "请打开健客模式。"));
    }

    #[test]
    fn eval_jsonl_pairs_become_polish_cases() {
        let dir = std::env::temp_dir().join(format!("local-voice-eval-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("eval_cases.jsonl");
        std::fs::write(
            &path,
            "{\"from\":\"杰森\",\"to\":\"JSON\",\"undone\":false}\n{\"from\":\"杰森\",\"to\":\"JSON\",\"undone\":true}\n",
        )
        .unwrap();
        let cases = load_eval_cases(&path).unwrap();
        assert_eq!(cases.len(), 2);
        assert_eq!(cases[0].raw, "杰森");
        assert_eq!(cases[0].expected, "JSON");
        assert!(!cases[0].negative);
        assert_eq!(cases[1].expected, "杰森");
        assert!(cases[1].negative);
        let mut dictionary = Dictionary::default();
        let live = retain_live_eval_cases(cases.clone(), &dictionary);
        assert_eq!(live.len(), 1);
        assert!(live[0].negative);
        dictionary.add_variant("JSON", "杰森");
        let live = retain_live_eval_cases(cases, &dictionary);
        assert_eq!(live.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
