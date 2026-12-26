use super::chars::*;
use super::numeral::{keeps_measure, spelled_digits};
use super::parse::*;

pub(in crate::numbers) fn rewrite_numeral(
    run: &str,
    before: Option<char>,
    following: &str,
) -> String {
    if IDIOMS.contains(&run) {
        return run.to_string();
    }
    if before == Some('几') {
        return run.to_string();
    }
    let next = following.chars().next();
    if let Some(ch) = next {
        if run.ends_with(['十', '百', '千', '万', '亿']) {
            if APPROX_FOLLOWERS.contains(ch) {
                return run.to_string();
            }
            if ch == '多' {
                let after = following.chars().nth(1);
                if run == "十"
                    || after.is_none()
                    || after
                        .map(|item| APPROX_DUO_FOLLOWERS.contains(item))
                        .unwrap_or(false)
                {
                    return run.to_string();
                }
            }
        }
    }
    let chars: Vec<char> = run.chars().collect();
    if chars.len() > 1 && chars.iter().all(|ch| is_plain_digit(*ch)) {
        let Some(spelled) = spelled_digits(run) else {
            return run.to_string();
        };
        if chars.len() >= 3
            || matches!(chars[0], '零' | '〇')
            || matches!(*chars.last().unwrap(), '零' | '〇')
        {
            return spelled;
        }
        return run.to_string();
    }
    let Some(value) = parse(run) else {
        return run.to_string();
    };
    if chars.len() == 1 && !keeps_measure(run, next) {
        return run.to_string();
    }
    render(value, run)
}

pub(in crate::numbers) fn rewrite_decimal(
    left: &str,
    right: &str,
    following: Option<char>,
) -> Option<String> {
    if left.chars().count() == 1
        && right.chars().count() == 1
        && following.map(is_cjk).unwrap_or(false)
        && following
            .map(|ch| !DECIMAL_FOLLOWERS.contains(ch))
            .unwrap_or(false)
    {
        return None;
    }
    let value = parse(left)?;
    Some(format!("{}.{}", render(value, left), digits_of(right)?))
}

pub(in crate::numbers) fn take_while(
    chars: &[char],
    start: usize,
    pred: impl Fn(char) -> bool,
) -> usize {
    let mut index = start;
    while index < chars.len() && pred(chars[index]) {
        index += 1;
    }
    index
}
