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
    if marker(text).is_none() {
        return retract_stutter(text);
    }
    let mut out = text.to_owned();
    for _ in 0..3 {
        let (at, cue) = marker(&out)?;
        out = repair_once(&out, at, cue)?;
        if marker(&out).is_none() {
            return Some(out);
        }
    }
    None
}

fn retract_stutter(text: &str) -> Option<String> {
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

fn marker(text: &str) -> Option<(usize, &'static str)> {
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

/// Compare the withdrawn clause with the later statement and keep the
/// final conclusion.
fn conclude(clause: &str, correction: &str) -> String {
    if restates(clause, correction) {
        return correction.to_string();
    }
    overlay(clause, correction).unwrap_or_else(|| correction.to_string())
}

/// The later statement restates the earlier clause when it starts the same
/// way, or when it keeps the same ending and is itself a complete re-saying.
fn restates(clause: &str, correction: &str) -> bool {
    let prefix = shared_prefix(clause, correction).chars().count();
    let suffix = shared_suffix(clause, correction).chars().count();
    prefix >= 1
        || (suffix >= 2 && correction.chars().count() >= clause.chars().count())
}

/// Keep the unrevised opening of the earlier clause and put the later
/// statement in place of the part it revises.
fn overlay(clause: &str, correction: &str) -> Option<String> {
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
struct OverlayScore {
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

fn overlay_score(revised: &str, correction: &str) -> OverlayScore {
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

fn edit_distance(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let mut prev: Vec<usize> = (0..=right.len()).collect();
    let mut curr = vec![0; right.len() + 1];
    for (i, left_ch) in left.iter().enumerate() {
        curr[0] = i + 1;
        for (j, right_ch) in right.iter().enumerate() {
            let cost = usize::from(left_ch != right_ch);
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[right.len()]
}

fn split_last_clause(text: &str) -> (&str, &str) {
    match text.rfind(['，', ',', '。']) {
        Some(index) => {
            let split = index
                + text[index..]
                    .chars()
                    .next()
                    .map(char::len_utf8)
                    .unwrap_or(1);
            (&text[..split], text[split..].trim_start_matches(GAP))
        }
        None => ("", text.trim_start_matches(GAP)),
    }
}

fn split_first_clause(text: &str) -> (&str, &str) {
    match text.find(['，', ',', '。']) {
        Some(index) => (&text[..index], &text[index..]),
        None => (text, ""),
    }
}

fn shared_prefix<'a>(left: &'a str, right: &str) -> &'a str {
    let mut end = 0usize;
    for ((left_index, left_ch), right_ch) in left.char_indices().zip(right.chars()) {
        if left_ch != right_ch {
            break;
        }
        end = left_index + left_ch.len_utf8();
    }
    &left[..end]
}

fn shared_suffix<'a>(left: &'a str, right: &str) -> &'a str {
    let left_chars: Vec<(usize, char)> = left.char_indices().collect();
    let right_chars: Vec<char> = right.chars().collect();
    let mut matched = 0usize;
    while matched < left_chars.len()
        && matched < right_chars.len()
        && left_chars[left_chars.len() - 1 - matched].1
            == right_chars[right_chars.len() - 1 - matched]
    {
        matched += 1;
    }
    if matched == 0 {
        ""
    } else {
        &left[left_chars[left_chars.len() - matched].0..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn correction_keeps_the_final_conclusion() {
        for (input, expected) in [
            ("我们我们明天开会。", "我们明天开会。"),
            ("我，我想先确认。", "我想先确认。"),
            ("预算三百元，哦不对，改为五百元。", "预算五百元。"),
            ("费用是280.50元，我说错了，是320.60元。", "费用是320.60元。"),
            ("订在周三不对周四开会", "订在周四开会"),
            ("时间是3月8号，口误，3月9号。", "时间是3月9号。"),
            ("明天十一点，哦不对，改到十点半开会。", "明天十点半开会。"),
            ("发给张三，不对，发给李四。", "发给李四。"),
            ("通知王明，说错了，应该是陈平。", "通知陈平。"),
            ("费用300元，口误，400元，不对，450元。", "费用450元。"),
            ("折扣百分之二十，不对，是百分之三十。", "折扣百分之三十。"),
            ("明天开会不对，后天开会。", "后天开会。"),
            ("明天开会，不对，后天开会。", "后天开会。"),
            ("明天开会，不对，明天9点开会。", "明天9点开会。"),
            ("我们明天开会，不对，后天开会。", "我们后天开会。"),
            ("我们明天开会，不对，我们后天开会。", "我们后天开会。"),
            ("明天吃饭，不对，明天下雨。", "明天下雨。"),
            ("明天去超市，不对，明天去商店。", "明天去商店。"),
            ("明天吃饭不对，明天下雨。", "明天下雨。"),
            ("明天吃饭，说错了，明天下雨。", "明天下雨。"),
            ("明天去超市，我是说，明天去商店。", "明天去商店。"),
            ("订在周三，搞错了，周四开会。", "订在周四开会。"),
            ("明天开会，更正一下，后天开会。", "后天开会。"),
            ("他说周三，不对，周五。", "他说周五。"),
            ("发给刘洋和王五，不对，发给张三。", "发给张三。"),
            ("预算200元，不对，500美元。", "预算500美元。"),
        ] {
            assert_eq!(retract(input).as_deref(), Some(expected), "{input}");
            assert!(retract(expected).is_none(), "{expected}");
        }
    }

    #[test]
    fn ordinary_sentences_stay_unchanged() {
        for input in [
            "不要取消今天的会议。",
            "周三不对称",
            "今天会议预算1000元，张三承担300元。",
            "请保留原文",
        ] {
            assert_eq!(retract(input), None, "{input}");
        }
    }
}
