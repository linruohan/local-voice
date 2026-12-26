use super::CUES;

pub(super) fn retract_stutter(text: &str) -> Option<String> {
    for pronoun in ["我们", "我", "你们", "你"] {
        let Some(tail) = text
            .strip_prefix(pronoun)
            .map(|value| value.trim_start_matches(['，', ',', ' ']))
        else {
            continue;
        };
        let Some(rest) = tail.strip_prefix(pronoun) else {
            continue;
        };
        if rest.starts_with([
            '想', '打', '要', '明', '准', '去', '先', '来', '需', '可', '会',
        ]) {
            return Some(tail.to_string());
        }
    }
    None
}

pub(super) fn marker(text: &str) -> Option<(usize, &'static str)> {
    CUES.iter()
        .copied()
        .filter_map(|cue| find_cue(text, cue).map(|index| (index, cue)))
        .min_by(|left, right| left.0.cmp(&right.0).then(right.1.len().cmp(&left.1.len())))
}

fn find_cue(text: &str, cue: &str) -> Option<usize> {
    let mut start = 0usize;
    while let Some(offset) = text[start..].find(cue) {
        let index = start + offset;
        let after = &text[index + cue.len()..];
        // `不对称` contains `不对`, but it is not a spoken retraction.
        if cue == "不对" && after.starts_with('称') {
            start = index + cue.len();
            continue;
        }
        return Some(index);
    }
    None
}
