use super::{
    digits_of, is_cjk, is_number_char, is_plain_digit, number_text, rewrite_decimal,
    rewrite_numeral, take_while,
};

pub(super) fn replace_digit_runs(text: &str) -> String {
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

pub(super) fn replace_clocks(text: &str) -> String {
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

pub(super) fn replace_decimals(text: &str) -> String {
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

pub(super) fn replace_numerals(text: &str) -> String {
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
