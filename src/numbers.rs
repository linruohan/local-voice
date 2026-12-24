//! Turn spoken Chinese numbers into digits when the reading is unambiguous.
//!
//! The streaming model answers in characters: `一百零三`, `百分之七十六`.
//! Idioms such as `千万` and `万一` stay as they are.

const IDIOMS: &[&str] = &[
    "千万",
    "万万",
    "万一",
    "一一",
    "两两",
    "十万八千",
    "千千万万",
    "一五一十",
];
const SHI_FOLLOWERS: &str = "分足成全有之美拿";
const MEASURES: &str = "号月日岁元米度倍斤克吨厘";
const DECIMAL_FOLLOWERS: &str = "倍万元米度秒分斤克吨升";
const APPROX_FOLLOWERS: &str = "几余来";
const APPROX_DUO_FOLLOWERS: &str =
    "个位人岁名家条件天年周月日号点小时分秒块元万千亿米度倍斤克吨升层栋套辆批台座次回遍句项门";

fn digit_value(ch: char) -> Option<u32> {
    Some(match ch {
        '〇' | '零' => 0,
        '一' => 1,
        '二' | '两' => 2,
        '三' => 3,
        '四' => 4,
        '五' => 5,
        '六' => 6,
        '七' => 7,
        '八' => 8,
        '九' => 9,
        _ => return None,
    })
}

fn alias(ch: char) -> char {
    match ch {
        '幺' => '一',
        '洞' => '零',
        other => other,
    }
}

fn is_plain_digit(ch: char) -> bool {
    matches!(
        ch,
        '〇' | '零' | '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九'
    )
}

fn is_spoken_digit(ch: char) -> bool {
    is_plain_digit(ch) || ch == '幺' || ch == '洞'
}

fn is_number_char(ch: char) -> bool {
    digit_value(ch).is_some() || matches!(ch, '十' | '百' | '千' | '万' | '亿')
}

fn is_cjk(ch: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&ch)
}

fn parse(text: &str) -> Option<u64> {
    if text.is_empty() {
        return None;
    }
    let mut total = 0u64;
    let mut section = 0u64;
    let mut number = 0u64;
    let mut seen = false;
    let mut pending_digit = false;
    for ch in text.chars() {
        if let Some(value) = digit_value(ch) {
            if ch == '零' || ch == '〇' {
                number = 0;
                pending_digit = false;
                seen = true;
                continue;
            }
            if pending_digit {
                return None;
            }
            number = value as u64;
            pending_digit = true;
            seen = true;
        } else if matches!(ch, '十' | '百' | '千') {
            if !pending_digit && number == 0 {
                if ch != '十' {
                    return None;
                }
                number = 1;
            }
            let unit = match ch {
                '十' => 10,
                '百' => 100,
                _ => 1000,
            };
            section += number * unit;
            number = 0;
            pending_digit = false;
            seen = true;
        } else if ch == '万' || ch == '亿' {
            let value = section + number;
            if value == 0 {
                return None;
            }
            if ch == '万' {
                total += value * 10_000;
            } else {
                total = (total + value) * 100_000_000;
            }
            section = 0;
            number = 0;
            pending_digit = false;
            seen = true;
        } else {
            return None;
        }
    }
    if seen {
        Some(total + section + number)
    } else {
        None
    }
}

fn render(value: u64, source: &str) -> String {
    if source.contains('亿') && value >= 100_000_000 && value % 100_000_000 == 0 {
        return format!("{}亿", value / 100_000_000);
    }
    if source.contains('万') && value < 100_000_000 && value % 10_000 == 0 && value / 10_000 >= 10
    {
        return format!("{}万", value / 10_000);
    }
    value.to_string()
}

fn digits_of(text: &str) -> Option<String> {
    let mut out = String::new();
    for ch in text.chars() {
        out.push(char::from_digit(digit_value(ch)?, 10)?);
    }
    Some(out)
}

fn spelled_digits(run: &str) -> Option<String> {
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

fn number_text(token: &str) -> Option<String> {
    if let Some((whole, fraction)) = token.split_once('点') {
        if fraction.is_empty() || !fraction.chars().all(|ch| digit_value(ch).is_some()) {
            return None;
        }
        let value = parse(whole)?;
        return Some(format!("{}.{}", render(value, whole), digits_of(fraction)?));
    }
    Some(render(parse(token)?, token))
}

fn keeps_measure(run: &str, following: Option<char>) -> bool {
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

fn rewrite_numeral(run: &str, before: Option<char>, following: &str) -> String {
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

fn rewrite_decimal(left: &str, right: &str, following: Option<char>) -> Option<String> {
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

fn take_while(chars: &[char], start: usize, pred: impl Fn(char) -> bool) -> usize {
    let mut index = start;
    while index < chars.len() && pred(chars[index]) {
        index += 1;
    }
    index
}

fn tighten_spaced(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < chars.len() {
        if is_spoken_digit(chars[index]) || chars[index] == '点' {
            let start = index;
            let mut cursor = index;
            let mut digits = 0usize;
            let mut spaced = false;
            while cursor < chars.len() {
                if is_spoken_digit(chars[cursor]) || chars[cursor] == '点' {
                    digits += usize::from(is_spoken_digit(chars[cursor]));
                    cursor += 1;
                    continue;
                }
                if matches!(chars[cursor], ' ' | '\t' | '\u{3000}') {
                    let mut look = cursor;
                    while look < chars.len() && matches!(chars[look], ' ' | '\t' | '\u{3000}') {
                        look += 1;
                    }
                    if look < chars.len() && (is_spoken_digit(chars[look]) || chars[look] == '点')
                    {
                        spaced = true;
                        cursor = look;
                        continue;
                    }
                }
                break;
            }
            if spaced && digits >= 3 {
                for ch in &chars[start..cursor] {
                    if !matches!(ch, ' ' | '\t' | '\u{3000}') {
                        out.push(*ch);
                    }
                }
            } else {
                out.extend(chars[start..cursor].iter());
            }
            index = cursor;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn unalias(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < chars.len() {
        if is_spoken_digit(chars[index]) || chars[index] == '点' {
            let end = take_while(&chars, index, |ch| is_spoken_digit(ch) || ch == '点');
            let run = &chars[index..end];
            let spelled: Vec<char> = run
                .iter()
                .copied()
                .filter(|ch| is_spoken_digit(*ch))
                .collect();
            let rewrite = spelled.len() >= 2
                && !(spelled.iter().all(|ch| *ch == '幺' || *ch == '洞')
                    && run.windows(2).any(|pair| pair[0] == pair[1]));
            if rewrite {
                for ch in run {
                    out.push(alias(*ch));
                }
            } else {
                out.extend(run.iter());
            }
            index = end;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn replace_percent(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        if chars[index..].starts_with(&['百', '分', '之']) {
            let mut cursor = index + 3;
            let num_start = cursor;
            cursor = take_while(&chars, cursor, is_number_char);
            if cursor < chars.len() && chars[cursor] == '点' {
                let frac = take_while(&chars, cursor + 1, is_plain_digit);
                if frac > cursor + 1 {
                    cursor = frac;
                }
            }
            if cursor > num_start {
                let token: String = chars[num_start..cursor].iter().collect();
                let written = if token == "百" {
                    Some("100".to_string())
                } else {
                    number_text(&token)
                };
                if let Some(value) = written {
                    out.push_str(&value);
                    out.push('%');
                    let mut look = cursor;
                    while look < chars.len() && matches!(chars[look], ' ' | '\t') {
                        look += 1;
                    }
                    if chars[look..].len() >= 7 {
                        let word: String = chars[look..look + 7].iter().collect();
                        if word.eq_ignore_ascii_case("percent") {
                            let after = chars.get(look + 7).copied();
                            if !after.map(|ch| ch.is_ascii_alphabetic()).unwrap_or(false) {
                                cursor = look + 7;
                            }
                        }
                    }
                    index = cursor;
                    continue;
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn replace_years(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        if index + 4 < chars.len()
            && chars[index..index + 4].iter().all(|ch| is_plain_digit(*ch))
            && chars[index + 4] == '年'
        {
            let token: String = chars[index..index + 4].iter().collect();
            if let Some(digits) = digits_of(&token) {
                out.push_str(&digits);
                out.push('年');
                index += 5;
                continue;
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn replace_addresses(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        if is_plain_digit(chars[index]) {
            let mut parts: Vec<String> = Vec::new();
            let mut cursor = index;
            loop {
                let end = take_while(&chars, cursor, is_plain_digit);
                if end == cursor {
                    break;
                }
                parts.push(chars[cursor..end].iter().collect());
                cursor = end;
                if cursor < chars.len()
                    && chars[cursor] == '点'
                    && cursor + 1 < chars.len()
                    && is_plain_digit(chars[cursor + 1])
                {
                    cursor += 1;
                    continue;
                }
                break;
            }
            if parts.len() >= 3 {
                let written: Vec<String> =
                    parts.iter().filter_map(|part| digits_of(part)).collect();
                if written.len() == parts.len() {
                    out.push_str(&written.join("."));
                    index = cursor;
                    continue;
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn replace_digit_runs(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        if is_plain_digit(chars[index]) {
            let end = take_while(&chars, index, is_plain_digit);
            if end - index >= 6 {
                let token: String = chars[index..end].iter().collect();
                if let Some(digits) = digits_of(&token) {
                    out.push_str(&digits);
                    index = end;
                    continue;
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn replace_clocks(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        if is_number_char(chars[index]) {
            let end = take_while(&chars, index, is_number_char);
            if end < chars.len() && chars[end] == '点' {
                let follow = chars.get(end + 1).copied();
                let token: String = chars[index..end].iter().collect();
                let decimal = follow.map(is_plain_digit).unwrap_or(false);
                let clockish = matches!(follow, Some('半' | '钟' | '整' | '分') | None)
                    || follow.map(is_cjk).unwrap_or(false);
                // `一点事` stays a word; other clock readings such as `三点开会` become digits.
                if !decimal && clockish && token != "一" {
                    if let Some(written) = number_text(&token) {
                        out.push_str(&written);
                        out.push('点');
                        index = end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn replace_decimals(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        if is_number_char(chars[index]) {
            let left_end = take_while(&chars, index, is_number_char);
            if left_end < chars.len() && chars[left_end] == '点' {
                let right_end = take_while(&chars, left_end + 1, is_plain_digit);
                if right_end > left_end + 1 {
                    let left: String = chars[index..left_end].iter().collect();
                    let right: String = chars[left_end + 1..right_end].iter().collect();
                    if let Some(written) =
                        rewrite_decimal(&left, &right, chars.get(right_end).copied())
                    {
                        out.push_str(&written);
                        index = right_end;
                        continue;
                    }
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn replace_numerals(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        if is_number_char(chars[index]) {
            let end = take_while(&chars, index, is_number_char);
            let run: String = chars[index..end].iter().collect();
            let before = if index == 0 {
                None
            } else {
                Some(chars[index - 1])
            };
            let following: String = chars[end..].iter().collect();
            out.push_str(&rewrite_numeral(&run, before, &following));
            index = end;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn is_numeric_token(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let mut seen_dot = false;
    for ch in token.chars() {
        if ch == '.' {
            if seen_dot {
                return false;
            }
            seen_dot = true;
            continue;
        }
        if !ch.is_ascii_digit() {
            return false;
        }
    }
    token.chars().any(|ch| ch.is_ascii_digit())
}

fn math_value(token: &str) -> Option<String> {
    if is_numeric_token(token) {
        Some(token.to_string())
    } else {
        number_text(token)
    }
}

fn replace_math_once(text: &str) -> String {
    const OPS: &[(&str, &str)] = &[
        ("不等于", "≠"),
        ("加上", "+"),
        ("减去", "-"),
        ("乘以", "×"),
        ("除以", "÷"),
        ("等于", "="),
        ("加", "+"),
        ("减", "-"),
        ("乘", "×"),
        ("除", "÷"),
    ];
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let left_end = if chars[index].is_ascii_digit() {
            let mut end = take_while(&chars, index, |ch| ch.is_ascii_digit());
            if end < chars.len() && chars[end] == '.' {
                let frac = take_while(&chars, end + 1, |ch| ch.is_ascii_digit());
                if frac > end + 1 {
                    end = frac;
                }
            }
            end
        } else if is_number_char(chars[index]) {
            take_while(&chars, index, is_number_char)
        } else {
            0
        };
        if left_end > index {
            let mut cursor = left_end;
            while cursor < chars.len() && chars[cursor].is_whitespace() {
                cursor += 1;
            }
            let rest: String = chars[cursor..].iter().collect();
            if let Some((spoken, symbol)) = OPS.iter().find(|(word, _)| rest.starts_with(word)) {
                let mut right_at = cursor + spoken.chars().count();
                while right_at < chars.len() && chars[right_at].is_whitespace() {
                    right_at += 1;
                }
                let right_end = if right_at < chars.len() && chars[right_at].is_ascii_digit() {
                    let mut end = take_while(&chars, right_at, |ch| ch.is_ascii_digit());
                    if end < chars.len() && chars[end] == '.' {
                        let frac = take_while(&chars, end + 1, |ch| ch.is_ascii_digit());
                        if frac > end + 1 {
                            end = frac;
                        }
                    }
                    end
                } else if right_at < chars.len() && is_number_char(chars[right_at]) {
                    take_while(&chars, right_at, is_number_char)
                } else {
                    right_at
                };
                if right_end > right_at {
                    let left: String = chars[index..left_end].iter().collect();
                    let right: String = chars[right_at..right_end].iter().collect();
                    if let (Some(left_value), Some(right_value)) =
                        (math_value(&left), math_value(&right))
                    {
                        out.push_str(&left_value);
                        out.push_str(symbol);
                        out.push_str(&right_value);
                        index = right_end;
                        continue;
                    }
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

/// Rewrite spoken numbers, percentages and addresses.
/// `operators` also turns `加/减/乘/除/等于` into symbols when both sides are numbers.
pub fn to_arabic(text: &str, operators: bool) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut text = tighten_spaced(text);
    text = unalias(&text);
    text = replace_percent(&text);
    text = replace_years(&text);
    text = replace_addresses(&text);
    text = replace_digit_runs(&text);
    text = replace_clocks(&text);
    text = replace_decimals(&text);
    text = replace_numerals(&text);
    if operators {
        for _ in 0..8 {
            let next = replace_math_once(&text);
            if next == text {
                break;
            }
            text = next;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(spoken: &str, written: &str) {
        assert_eq!(to_arabic(spoken, false), written, "{spoken}");
    }

    #[test]
    fn whole_numbers_and_units() {
        check("一百零三", "103");
        check("三千五百", "3500");
        check("还有十五个文件", "还有15个文件");
        check("十二", "12");
        check("三千五百万元", "3500万元");
        check("十二亿", "12亿");
        check("一万二千元", "12000元");
        check("一万", "10000");
        check("十万", "10万");
        check("一亿", "1亿");
    }

    #[test]
    fn percents_addresses_clocks_dates() {
        check("百分之七十六", "76%");
        check("百分之百", "100%");
        check("增长了百分之七十六点五", "增长了76.5%");
        check("一九二点一六八点一点一", "192.168.1.1");
        check("二十六点五度", "26.5度");
        check("一点五倍", "1.5倍");
        check("三点五", "3.5");
        check("一点五", "1.5");
        check("下午三点半开会", "下午3点半开会");
        check("我们下午三点开会", "我们下午3点开会");
        check("明天九点钟", "明天9点钟");
        check("十点整出发", "10点整出发");
        check("一点事", "一点事");
        check("二〇二六年十月三号", "2026年10月3号");
    }

    #[test]
    fn phone_aliases_and_spaced_digits() {
        check(
            "我的手机号是幺三八零零幺三八零零零",
            "我的手机号是13800138000",
        );
        check(
            "服务器地址是幺九二点幺六八点幺点幺",
            "服务器地址是192.168.1.1",
        );
        check("工号是幺零零八六", "工号是10086");
        check("幺点五倍", "1.5倍");
        check("洞幺", "01");
        check("三 四 五 六 九", "34569");
        check("三四 五六 九", "34569");
        check("验证码是 三 四 五 六 九", "验证码是 34569");
        check("幺 九 二 点 幺 六 八 点 幺 点 幺", "192.168.1.1");
        check("一 二", "一 二");
        check("百 度 一 下", "百 度 一 下");
        check("房间号是三零五", "房间号是305");
        check("一三八〇〇一三八〇〇〇", "13800138000");
    }

    #[test]
    fn keeps_idioms_and_approximations() {
        check("一共五", "一共五");
        check("第 三 个", "第 三 个");
        check("还有三", "还有三");
        for text in ["黑洞洞的天", "山洞里", "幺妹来了", "漏洞百出"] {
            check(text, text);
        }
        for text in [
            "一五一十说清楚",
            "三三两两的人",
            "一二线城市的差别",
            "十分重要",
            "千万小心",
            "万一失败",
            "十全十美",
            "两个人",
            "一点事",
            "一点零碎",
            "三分之二的进度",
            "百八十块",
            "三三两两",
            "几十个人",
            "好几十个",
            "跑十几秒",
            "二十几岁",
            "一百多位",
            "一千多块",
            "三百来人",
            "十余年",
            "十多万",
        ] {
            check(text, text);
        }
        check("百分之九十九 percent", "99%");
        check("百分之九十九 percent 的几率", "99% 的几率");
        check("百分之九十九点五percent", "99.5%");
    }

    #[test]
    fn operators_need_numbers_on_both_sides() {
        assert_eq!(to_arabic("一百加三等于一百零三", false), "100加三等于103");
        assert_eq!(to_arabic("一百加三等于一百零三", true), "100+3=103");
        assert_eq!(to_arabic("三乘二等于六", true), "3×2=6");
        assert_eq!(to_arabic("十除以二等于五", true), "10÷2=5");
        assert_eq!(to_arabic("一百加上三十", true), "100+30");
        assert_eq!(to_arabic("二十三减七不等于十六", true), "23-7≠16");
        assert_eq!(to_arabic("减去十二", true), "减去12");
        assert_eq!(to_arabic("三个人加两个人", true), "三个人加两个人");
        assert_eq!(to_arabic("我加上一句", true), "我加上一句");
        assert_eq!(to_arabic("", true), "");
        assert_eq!(to_arabic("hello", true), "hello");
    }
}
