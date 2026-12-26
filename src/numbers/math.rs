use super::{is_number_char, number_text, take_while};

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

pub(super) fn replace_math_once(text: &str) -> String {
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
