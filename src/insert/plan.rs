use unicode_general_category::{get_general_category, GeneralCategory};
use unicode_normalization::UnicodeNormalization;

/// Drop control characters that would otherwise become stray keys, then NFC.
pub fn sanitize_typed(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch == '\n' || ch == '\t' {
                ch
            } else if ch.is_control() || ch == '\u{2028}' || ch == '\u{2029}' {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>()
        .nfc()
        .collect()
}

/// Editors disagree about how many Backspaces erase these characters.
pub(super) fn unsafe_rewrite_char(ch: char) -> bool {
    let code = ch as u32;
    code > 0xFFFF
        || matches!(
            get_general_category(ch),
            GeneralCategory::Control
                | GeneralCategory::Format
                | GeneralCategory::Surrogate
                | GeneralCategory::PrivateUse
                | GeneralCategory::Unassigned
                | GeneralCategory::NonspacingMark
                | GeneralCategory::SpacingMark
                | GeneralCategory::EnclosingMark
        )
        || (0x1100..=0x11FF).contains(&code)
}

/// How many trailing characters to delete, and what to type afterwards.
pub fn edit_plan(previous: &str, next: &str) -> (usize, String) {
    let old: Vec<char> = previous.chars().collect();
    let new: Vec<char> = next.chars().collect();
    let mut keep = 0usize;
    while keep < old.len() && keep < new.len() && old[keep] == new[keep] {
        keep += 1;
    }
    (old.len() - keep, new[keep..].iter().collect())
}
