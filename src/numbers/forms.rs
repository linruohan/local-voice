use super::{is_number_char, is_plain_digit, number_text, take_while};

pub(super) fn replace_percent(text: &str) -> String {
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
