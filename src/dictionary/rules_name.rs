use super::is_cjk;

/// Isolated Han span rewritten as an English proper name.
pub(super) fn han_english_name(original: &str, edited: &str) -> Option<(String, String)> {
    let original = original.trim();
    let edited = edited.trim();
    let prefix = original
        .chars()
        .zip(edited.chars())
        .take_while(|(left, right)| left == right)
        .count();
    let left: Vec<char> = original.chars().skip(prefix).collect();
    let right: Vec<char> = edited.chars().skip(prefix).collect();
    let tail = left
        .iter()
        .rev()
        .zip(right.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    if left.len() < tail || right.len() < tail {
        return None;
    }
    let wrong: String = left[..left.len() - tail].iter().collect();
    let name: String = right[..right.len() - tail].iter().collect();
    if !(2..=8).contains(&wrong.chars().count())
        || !wrong.chars().all(is_cjk)
        || wrong.chars().any(is_name_function_char)
        || !(3..=18).contains(&name.len())
        || !name.as_bytes()[0].is_ascii_uppercase()
        || !name.chars().all(|ch| ch.is_ascii_alphabetic())
        || original.matches(&wrong).count() != 1
    {
        return None;
    }
    Some((wrong, name))
}

pub(super) fn is_name_function_char(ch: char) -> bool {
    matches!(
        ch,
        '的' | '了'
            | '是'
            | '在'
            | '和'
            | '与'
            | '或'
            | '就'
            | '都'
            | '也'
            | '把'
            | '被'
            | '吗'
            | '呢'
            | '吧'
    )
}
