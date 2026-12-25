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
}
