use super::text::{edit_distance, shared_prefix, shared_suffix};

/// Compare the withdrawn clause with the later statement and keep the
/// final conclusion.
pub(super) fn conclude(clause: &str, correction: &str) -> String {
    if restates(clause, correction) {
        return correction.to_string();
    }
    overlay(clause, correction).unwrap_or_else(|| correction.to_string())
}

/// The later statement restates the earlier clause when it starts the same
/// way, or when it keeps the same ending and is itself a complete re-saying.
pub(super) fn restates(clause: &str, correction: &str) -> bool {
    let prefix = shared_prefix(clause, correction).chars().count();
    let suffix = shared_suffix(clause, correction).chars().count();
    prefix >= 1 || (suffix >= 2 && correction.chars().count() >= clause.chars().count())
}

/// Keep the unrevised opening of the earlier clause and put the later
/// statement in place of the part it revises.
pub(super) fn overlay(clause: &str, correction: &str) -> Option<String> {
    let mut best: Option<(usize, OverlayScore)> = None;
    for (index, _) in clause.char_indices() {
        let revised = &clause[index..];
        if revised.is_empty() {
            continue;
        }
        let score = overlay_score(revised, correction);
        if best.is_none_or(|(_, current)| score > current) {
            best = Some((index, score));
        }
    }
    let (index, score) = best?;
    if index == 0 || !score.aligns() {
        return None;
    }
    Some(format!("{}{correction}", &clause[..index]))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct OverlayScore {
    fit: i32,
    closeness: i32,
    shared: i32,
    kept: i32,
}

impl OverlayScore {
    fn aligns(self) -> bool {
        self.shared > 0 || self.closeness >= -1
    }
}

impl Ord for OverlayScore {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.fit
            .cmp(&other.fit)
            .then(self.closeness.cmp(&other.closeness))
            .then(self.shared.cmp(&other.shared))
            .then(self.kept.cmp(&other.kept))
    }
}

impl PartialOrd for OverlayScore {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

pub(super) fn overlay_score(revised: &str, correction: &str) -> OverlayScore {
    let prefix = shared_prefix(revised, correction).chars().count() as i32;
    let suffix = shared_suffix(revised, correction).chars().count() as i32;
    let revised_len = revised.chars().count() as i32;
    let correction_len = correction.chars().count() as i32;
    OverlayScore {
        fit: prefix + suffix - edit_distance(revised, correction) as i32,
        closeness: -(revised_len - correction_len).abs(),
        shared: prefix + suffix,
        kept: -revised_len,
    }
}
