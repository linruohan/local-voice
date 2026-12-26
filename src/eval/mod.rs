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

mod hits;
#[cfg(test)]
use hits::contains_term;
pub use hits::{alphanumeric_changed, hotword_report, term_hits, HotwordArm, HotwordReport};

mod cases;
pub use cases::{
    append_eval_case, builtin_cases, eval_cases_path, eval_pair_ok, load_eval_cases,
    retain_live_eval_cases,
};

#[cfg(test)]
mod tests;
