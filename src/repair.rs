//! Delete only an explicitly retracted phrase. Nothing new is generated.

const CUES: [&str; 4] = ["不对", "说错了", "口误", "更正一下"];
const GAP: &[char] = &['，', ',', '。', ' ', '…'];
const NUM: &str = "0123456789零〇一二三四五六七八九十百千万亿两";
const TO: &[&str] = &[
    "收件人是",
    "负责人是",
    "抄送给",
    "发给",
    "交给",
    "转给",
    "通知",
    "告诉",
    "联系",
];

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
enum Slot {
    Money(&'static str),
    Percent,
    Week,
    Day,
    Date(bool),
    Clock(bool),
    Person(&'static str),
    City,
}

/// Return the sentence with a clearly retracted value removed.
/// Negation, quotation, ranges and mismatched types stay unchanged.
pub fn retract(text: &str) -> Option<String> {
    if text.len() > 1024 || text.chars().count() > 256 || unsafe_context(text) {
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

fn number(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|ch| NUM.contains(ch))
}

fn decimal(text: &str) -> bool {
    number(text)
        || text
            .split_once(['.', '点'])
            .is_some_and(|(left, right)| number(left) && number(right))
}

fn name(text: &str) -> bool {
    let mut letters = text.chars();
    let Some(first) = letters.next() else {
        return false;
    };
    if first.is_ascii_uppercase() {
        return (2..=18).contains(&text.len()) && letters.all(|ch| ch.is_ascii_alphabetic());
    }
    "小老赵钱孙李周吴郑王冯陈褚卫蒋沈韩杨朱秦许何吕张孔曹严金魏陶姜谢林罗马胡郭刘徐董黄杜袁唐叶丁宋萧顾高包彭陆江蔡梁邓苏肖田程方于曾范".contains(first)
        && (2..=3).contains(&text.chars().count())
        && letters.all(|ch| {
            ('\u{4e00}'..='\u{9fff}').contains(&ch)
                && !"和或也并与及再呢吧吗还要去都的给在到".contains(ch)
        })
}

fn slot(text: &str, role: Option<&'static str>) -> Option<Slot> {
    if let Some(verb) = role {
        return name(text).then_some(Slot::Person(verb));
    }
    for unit in ["元", "块钱", "块", "美元", "欧元"] {
        if text.strip_suffix(unit).is_some_and(decimal) {
            return Some(Slot::Money(unit));
        }
    }
    if text
        .strip_suffix(['%', '％'])
        .or_else(|| text.strip_prefix("百分之"))
        .is_some_and(decimal)
    {
        return Some(Slot::Percent);
    }
    if ["周", "星期", "礼拜"].iter().any(|prefix| {
        text.strip_prefix(prefix)
            .is_some_and(|day| day.chars().count() == 1 && "一二三四五六日天1234567".contains(day))
    }) {
        return Some(Slot::Week);
    }
    if matches!(text, "今天" | "明天" | "后天" | "大后天" | "昨天") {
        return Some(Slot::Day);
    }
    if let Some(date) = text.strip_suffix(['号', '日']) {
        let (year, month_day) = match date.split_once('年') {
            Some((year, month_day)) if number(year) => (true, month_day),
            Some(_) => return None,
            None => (false, date),
        };
        if month_day
            .split_once('月')
            .is_some_and(|(month, day)| number(month) && number(day))
        {
            return Some(Slot::Date(year));
        }
    }
    let period = ["上午", "下午", "晚上", "凌晨", "中午", "早上", "傍晚"]
        .into_iter()
        .find_map(|prefix| text.strip_prefix(prefix));
    let time = period.unwrap_or(text);
    if time.split_once('点').is_some_and(|(hour, minute)| {
        number(hour)
            && (minute.is_empty()
                || minute == "半"
                || minute.strip_suffix('分').is_some_and(number))
    }) || time
        .split_once([':', '：'])
        .is_some_and(|(hour, minute)| number(hour) && number(minute) && minute.len() == 2)
    {
        return Some(Slot::Clock(period.is_some()));
    }
    matches!(
        text,
        "北京"
            | "上海"
            | "广州"
            | "深圳"
            | "杭州"
            | "成都"
            | "重庆"
            | "南京"
            | "苏州"
            | "武汉"
            | "西安"
            | "天津"
    )
    .then_some(Slot::City)
}

fn marker(text: &str) -> Option<(usize, &'static str)> {
    CUES.into_iter()
        .filter_map(|cue| text.find(cue).map(|index| (index, cue)))
        .min_by_key(|found| found.0)
}

fn unsafe_context(text: &str) -> bool {
    text.contains([
        '?', '？', '“', '”', '「', '」', '‘', '’', '"', '《', '》', '（', '）', '(', ')', '/',
        '\\', '@', '=', '`', '+', '-', '~', '～', '—', '、',
    ]) || text.chars().any(char::is_control)
        || text
            .replace("不对", "")
            .contains(['不', '没', '否', '别', '勿', '未', '非'])
        || [
            "禁止",
            "取消",
            "反对",
            "逐字",
            "保持原样",
            "原封不动",
            "原话",
            "可能是",
            "或者",
            "还是",
            "如果说",
            "假设",
            "举例",
            "原文",
            "示例",
            "他说",
            "她说",
            "有人说",
            "据说",
        ]
        .iter()
        .any(|phrase| text.contains(phrase))
}

fn trim_cue<'a>(text: &'a str, choices: &[&str], left: bool) -> &'a str {
    let trim = |value: &'a str| {
        if left {
            value.trim_end_matches(GAP)
        } else {
            value.trim_start_matches(GAP)
        }
    };
    let text = trim(text);
    for word in choices {
        let rest = if left {
            text.strip_suffix(word)
        } else {
            text.strip_prefix(word)
        };
        if let Some(rest) = rest {
            return trim(rest);
        }
    }
    text
}

fn repair_once(text: &str, at: usize, cue: &str) -> Option<String> {
    let fillers: &[&str] = if cue == "说错了" {
        &["哦", "啊", "呃", "嗯", "我"]
    } else {
        &["哦", "啊", "呃", "嗯"]
    };
    let left = trim_cue(&text[..at], fillers, true);
    let mut right = trim_cue(
        &text[at + cue.len()..],
        &[
            "应该改成",
            "应该是",
            "改成",
            "改为",
            "改到",
            "换成",
            "换到",
            "是",
        ],
        false,
    );
    let (index, kind) = left
        .char_indices()
        .rev()
        .take(20)
        .filter_map(|(start, _)| {
            let prefix = &left[..start];
            let role = TO
                .iter()
                .copied()
                .find(|verb| prefix.trim_end().ends_with(verb));
            slot(&left[start..], role)
                .or_else(|| slot(&left[start..], None))
                .map(|found| (start, found))
        })
        .last()?;
    let before = &left[..index];
    if before.ends_with(|ch: char| NUM.contains(ch) || "年月点:：.¥￥$到至和或及与".contains(ch))
        && !before.ends_with("改到")
        && !before.ends_with("定到")
    {
        return None;
    }
    if before.ends_with([',', '，', ' '])
        && before
            .trim_end_matches([',', '，', ' '])
            .ends_with(|ch: char| NUM.contains(ch))
    {
        return None;
    }
    if [
        "超过", "最多", "至少", "大于", "小于", "如果", "除非", "要是", "只要", "只限",
    ]
    .iter()
    .any(|word| before.contains(word))
    {
        return None;
    }
    let role = if let Slot::Person(verb) = kind {
        right = right.strip_prefix(verb).unwrap_or(right);
        Some(verb)
    } else {
        None
    };
    let end = right
        .char_indices()
        .map(|(index, ch)| index + ch.len_utf8())
        .take(20)
        .filter(|&index| slot(&right[..index], role) == Some(kind))
        .last()?;
    let after = &right[end..];
    if matches!(kind, Slot::Money(_))
        && cue == "不对"
        && [&left[index..], &right[..end]].iter().any(|value| {
            value.contains(['千', '万', '亿'])
                || value
                    .split(['.', '点'])
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .filter(|ch| ch.is_ascii_digit())
                    .count()
                    >= 4
        })
    {
        let link = text[at + cue.len()..].trim_start_matches(GAP);
        if !["改成", "改为", "应该改成", "换成"]
            .iter()
            .any(|word| link.starts_with(word))
        {
            return None;
        }
    }
    if left[index..] == right[..end]
        || after.starts_with(|ch: char| NUM.contains(ch) || "年月点分:：%％".contains(ch))
        || (after.starts_with([',', '，'])
            && after
                .trim_start_matches([',', '，'])
                .starts_with(|ch: char| ch.is_ascii_digit()))
        || after.starts_with('.') && after[1..].starts_with(|ch: char| ch.is_ascii_digit())
        || [
            "以上",
            "以下",
            "以内",
            "以外",
            "左右还是",
            "到",
            "至",
            "和",
            "或",
            "也不",
            "也错",
            "哪",
            "都",
            "吗",
        ]
        .iter()
        .any(|word| after.starts_with(word))
        || matches!(kind, Slot::Person(_))
            && !after.is_empty()
            && !after.starts_with(['，', '。', '！', ',', ' ', '!', '.'])
        || before.contains('说')
        || before.contains('写')
    {
        return None;
    }
    Some(format!("{before}{right}"))
}

#[cfg(test)]
mod tests {
    use super::retract;

    #[test]
    fn explicit_edits_only_remove_retracted_material() {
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
        ] {
            assert_eq!(retract(input).as_deref(), Some(expected), "{input}");
            assert!(retract(expected).is_none(), "{expected}");
        }
    }

    #[test]
    fn retain_negation_quotes_ranges_and_mismatched_revisions() {
        for input in [
            "别发给王五，不对，是李四。",
            "我不想改到周四，不对，周五。",
            "不要取消今天的会议。",
            "如果预算是500元，不对，600元就告诉我。",
            "他说周三，不对，周五。",
            "十元不对，二十元也不对。",
            "“周三，不对，是周四”写两次。",
            "周一，不对，是周二吗",
            "周三不对称",
            "从100元到200元，不对，300元。",
            "预算200元，不对，500美元。",
            "最多五十元，不对，八十元",
            "时间是十点，不对，是十一月。",
            "发给刘洋和王五，不对，发给张三。",
            "今天会议预算1000元，张三承担300元。",
            "请保留原文，周一不对周三。",
        ] {
            assert_eq!(retract(input), None, "{input}");
        }
    }
}
