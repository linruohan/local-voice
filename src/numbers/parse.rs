use super::chars::*;

pub(in crate::numbers) fn parse(text: &str) -> Option<u64> {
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

pub(in crate::numbers) fn render(value: u64, source: &str) -> String {
    if source.contains('亿') && value >= 100_000_000 && value % 100_000_000 == 0 {
        return format!("{}亿", value / 100_000_000);
    }
    if source.contains('万') && value < 100_000_000 && value % 10_000 == 0 && value / 10_000 >= 10
    {
        return format!("{}万", value / 10_000);
    }
    value.to_string()
}

pub(in crate::numbers) fn digits_of(text: &str) -> Option<String> {
    let mut out = String::new();
    for ch in text.chars() {
        out.push(char::from_digit(digit_value(ch)?, 10)?);
    }
    Some(out)
}
