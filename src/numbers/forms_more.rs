use super::{digits_of, is_plain_digit, take_while};

pub(super) fn replace_years(text: &str) -> String {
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

pub(super) fn replace_addresses(text: &str) -> String {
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
