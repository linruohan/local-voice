pub(in crate::numbers) const IDIOMS: &[&str] = &[
    "千万",
    "万万",
    "万一",
    "一一",
    "两两",
    "十万八千",
    "千千万万",
    "一五一十",
];
pub(in crate::numbers) const SHI_FOLLOWERS: &str = "分足成全有之美拿";
pub(in crate::numbers) const MEASURES: &str = "号月日岁元米度倍斤克吨厘";
pub(in crate::numbers) const DECIMAL_FOLLOWERS: &str = "倍万元米度秒分斤克吨升";
pub(in crate::numbers) const APPROX_FOLLOWERS: &str = "几余来";
pub(in crate::numbers) const APPROX_DUO_FOLLOWERS: &str =
    "个位人岁名家条件天年周月日号点小时分秒块元万千亿米度倍斤克吨升层栋套辆批台座次回遍句项门";

pub(in crate::numbers) fn digit_value(ch: char) -> Option<u32> {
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

pub(in crate::numbers) fn alias(ch: char) -> char {
    match ch {
        '幺' => '一',
        '洞' => '零',
        other => other,
    }
}

pub(in crate::numbers) fn is_plain_digit(ch: char) -> bool {
    matches!(
        ch,
        '〇' | '零' | '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九'
    )
}

pub(in crate::numbers) fn is_spoken_digit(ch: char) -> bool {
    is_plain_digit(ch) || ch == '幺' || ch == '洞'
}

pub(in crate::numbers) fn is_number_char(ch: char) -> bool {
    digit_value(ch).is_some() || matches!(ch, '十' | '百' | '千' | '万' | '亿')
}

pub(in crate::numbers) fn is_cjk(ch: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&ch)
}
