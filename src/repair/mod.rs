//! Repair an explicit spoken correction by comparing the retracted clause
//! with the later conclusion. The output is the final intended sentence.

const CUES: &[&str] = &[
    "更正一下",
    "纠正一下",
    "我说错了",
    "说错了",
    "搞错了",
    "我是说",
    "哦不对",
    "啊不对",
    "不对",
    "口误",
    "说错",
    "更正",
];
const GAP: &[char] = &['，', ',', '。', ' ', '…', '！', '!', '哦', '啊', '呃'];
const CONCLUSION_LEAD: &[&str] = &[
    "应该改成",
    "应该是",
    "改成",
    "改为",
    "改到",
    "换成",
    "换到",
    "是",
];

/// Return the sentence after an explicit correction.
/// The earlier clause is withdrawn; the later clause is compared with it
/// and the final conclusion is kept.
pub fn retract(text: &str) -> Option<String> {
    if text.len() > 1024 || text.chars().count() > 256 {
        return None;
    }
    if cues::marker(text).is_none() {
        return cues::retract_stutter(text);
    }
    let mut out = text.to_owned();
    for _ in 0..3 {
        let (at, cue) = cues::marker(&out)?;
        out = repair_once(&out, at, cue)?;
        if cues::marker(&out).is_none() {
            return Some(out);
        }
    }
    None
}

fn repair_once(text: &str, at: usize, cue: &str) -> Option<String> {
    let left = text[..at].trim_end_matches(GAP);
    let right = strip_conclusion_lead(text[at + cue.len()..].trim_start_matches(GAP));
    if left.is_empty() || right.is_empty() {
        return None;
    }
    let (head, clause) = split_last_clause(left);
    let (correction, tail) = split_first_clause(right);
    if clause.is_empty() || correction.is_empty() || clause == correction {
        return None;
    }
    let conclusion = conclude(clause, correction);
    Some(format!("{head}{conclusion}{tail}"))
}

fn strip_conclusion_lead(text: &str) -> &str {
    let text = text.trim_start_matches(GAP);
    for lead in CONCLUSION_LEAD {
        if let Some(rest) = text.strip_prefix(lead) {
            return rest.trim_start_matches(GAP);
        }
    }
    text
}

mod cues;
mod overlay;
mod text;
use overlay::conclude;
use text::{split_first_clause, split_last_clause};

#[cfg(test)]
mod tests;
