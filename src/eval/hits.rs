use serde::Serialize;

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

pub(super) fn contains_term(text: &str, term: &str) -> bool {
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
