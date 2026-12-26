use super::words::{has_particle_edge, is_function_word};
use super::{is_cjk, Change};

pub(super) fn is_learnable(change: &Change) -> bool {
    let from: Vec<char> = change.from.chars().collect();
    let to: Vec<char> = change.to.chars().collect();
    if from.is_empty() || to.is_empty() {
        return false;
    }
    if from.len() > 12 || to.len() > 16 {
        return false;
    }
    if change.from == change.to {
        return false;
    }
    if change.to.contains(&change.from) || change.from.contains(&change.to) {
        return false;
    }
    if has_meaning_marker(&change.from) || has_meaning_marker(&change.to) {
        return false;
    }
    if crate::letters::abbreviation_pair(&change.from, &change.to) {
        return false;
    }
    let informative = |value: &[char]| value.iter().any(|ch| ch.is_alphanumeric() || is_cjk(*ch));
    informative(&from) && informative(&to)
}

/// Auto-learn may record a candidate, but a one-character or function-word
/// rewrite stays pending until the user adds it by hand.
pub(super) fn is_auto_promotable(change: &Change) -> bool {
    let from = change.from.trim();
    let to = change.to.trim();
    if from.chars().count() < 2 || to.chars().count() < 2 {
        return false;
    }
    if has_particle_edge(from) || has_particle_edge(to) {
        return false;
    }
    if is_function_word(from) || is_function_word(to) {
        return false;
    }
    let from_cjk = from.chars().all(is_cjk);
    let to_cjk = to.chars().all(is_cjk);
    if from_cjk && to_cjk {
        let count = from.chars().count();
        if count != to.chars().count() || !(3..=10).contains(&count) {
            return false;
        }
        return crate::phonetic::near_sound(from, to);
    }
    true
}

pub(super) fn has_meaning_marker(value: &str) -> bool {
    value.chars().any(|ch| {
        ch.is_ascii_digit()
            || matches!(
                ch,
                '零' | '〇'
                    | '一'
                    | '二'
                    | '三'
                    | '四'
                    | '五'
                    | '六'
                    | '七'
                    | '八'
                    | '九'
                    | '十'
                    | '百'
                    | '千'
                    | '万'
                    | '亿'
                    | '两'
                    | '幺'
                    | '不'
                    | '没'
                    | '未'
                    | '无'
            )
    })
}
