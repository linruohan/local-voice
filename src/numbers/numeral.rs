use super::chars::*;
use super::parse::*;

pub(in crate::numbers) fn spelled_digits(run: &str) -> Option<String> {
    if IDIOMS.contains(&run) {
        return None;
    }
    let chars: Vec<char> = run.chars().collect();
    if chars
        .windows(2)
        .any(|pair| pair[0] == pair[1] && pair[0] != '零' && pair[0] != '〇')
    {
        return None;
    }
    digits_of(run)
}

pub(in crate::numbers) fn number_text(token: &str) -> Option<String> {
    if let Some((whole, fraction)) = token.split_once('点') {
        if fraction.is_empty() || !fraction.chars().all(|ch| digit_value(ch).is_some()) {
            return None;
        }
        let value = parse(whole)?;
        return Some(format!("{}.{}", render(value, whole), digits_of(fraction)?));
    }
    Some(render(parse(token)?, token))
}

pub(in crate::numbers) fn keeps_measure(run: &str, following: Option<char>) -> bool {
    if run == "十" {
        return following
            .map(|ch| !SHI_FOLLOWERS.contains(ch))
            .unwrap_or(true);
    }
    if run.chars().count() == 1 && digit_value(run.chars().next().unwrap()).is_some() {
        return following.map(|ch| MEASURES.contains(ch)).unwrap_or(false);
    }
    false
}
