use super::boundary::is_learn_boundary;
use super::rules::has_meaning_marker;

/// One replaced span of the diff (`heard` → `corrected`) with the whole
/// character sequences it sits in, so it can be grown into a word pair.
pub(in crate::dictionary) struct LearnSpan<'a> {
    pub(in crate::dictionary) heard: &'a [char],
    pub(in crate::dictionary) corrected: &'a [char],
    pub(in crate::dictionary) heard_start: usize,
    pub(in crate::dictionary) heard_end: usize,
    pub(in crate::dictionary) corr_start: usize,
    pub(in crate::dictionary) corr_end: usize,
    pub(in crate::dictionary) from: &'a str,
    pub(in crate::dictionary) to: &'a str,
}

/// Grow a one- or two-character Han edit with matching content characters so
/// `剑` → `健` inside `三剑客` is learned as `剑客` → `健客`.
pub(in crate::dictionary) fn expand_learn_pair(span: &LearnSpan<'_>) -> (String, String) {
    let LearnSpan {
        heard,
        corrected,
        heard_start,
        heard_end,
        corr_start,
        corr_end,
        from,
        to,
    } = *span;
    let from_len = from.chars().count();
    let to_len = to.chars().count();
    if from_len == 0
        || to_len == 0
        || from_len > 2
        || to_len > 2
        || !from.chars().all(is_han)
        || !to.chars().all(is_han)
    {
        return (from.to_string(), to.to_string());
    }
    let mut left = 0usize;
    while left < 2
        && heard_start > left
        && corr_start > left
        && heard[heard_start - left - 1] == corrected[corr_start - left - 1]
        && is_content_han(heard[heard_start - left - 1])
    {
        left += 1;
    }
    let mut right = 0usize;
    while right < 2
        && heard_end + right < heard.len()
        && corr_end + right < corrected.len()
        && heard[heard_end + right] == corrected[corr_end + right]
        && is_content_han(heard[heard_end + right])
    {
        right += 1;
    }
    let (use_left, use_right) = if right >= 2 {
        (0, 2)
    } else if left >= 2 {
        (2, 0)
    } else if right >= 1 {
        (0, right)
    } else {
        (left, 0)
    };
    if use_left == 0 && use_right == 0 {
        return (from.to_string(), to.to_string());
    }
    let expanded_from: String = heard[heard_start - use_left..heard_end + use_right]
        .iter()
        .collect();
    let expanded_to: String = corrected[corr_start - use_left..corr_end + use_right]
        .iter()
        .collect();
    if expanded_from.chars().count() <= 8 && expanded_from != expanded_to {
        (expanded_from, expanded_to)
    } else {
        (from.to_string(), to.to_string())
    }
}

pub(in crate::dictionary) fn is_han(ch: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&ch)
}

pub(in crate::dictionary) fn is_content_han(ch: char) -> bool {
    is_han(ch) && !is_learn_boundary(ch) && !has_meaning_marker(&ch.to_string())
}
