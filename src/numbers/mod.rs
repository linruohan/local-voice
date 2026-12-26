//! Turn spoken Chinese numbers into digits when the reading is unambiguous.
//!
//! The streaming model answers in characters: `一百零三`, `百分之七十六`.
//! Idioms such as `千万` and `万一` stay as they are.

mod chars;
mod numeral;
mod numeral_rewrite;
mod parse;
pub(in crate::numbers) use chars::*;
pub(in crate::numbers) use numeral::*;
pub(in crate::numbers) use numeral_rewrite::*;
pub(in crate::numbers) use parse::*;

mod digits;
mod forms;
mod forms_more;
mod math;
mod rewrite;

/// Rewrite spoken numbers, percentages and addresses.
/// `operators` also turns `加/减/乘/除/等于` into symbols when both sides are numbers.
pub fn to_arabic(text: &str, operators: bool) -> String {
    if text.is_empty() {
        return String::new();
    }
    if !needs_number_rewrite(text, operators) {
        return text.to_string();
    }
    let mut text = rewrite::tighten_spaced(text);
    text = rewrite::unalias(&text);
    text = forms::replace_percent(&text);
    text = forms_more::replace_years(&text);
    text = forms_more::replace_addresses(&text);
    text = digits::replace_digit_runs(&text);
    text = digits::replace_clocks(&text);
    text = digits::replace_decimals(&text);
    text = digits::replace_numerals(&text);
    if operators {
        for _ in 0..8 {
            let next = math::replace_math_once(&text);
            if next == text {
                break;
            }
            text = next;
        }
    }
    text
}

fn needs_number_rewrite(text: &str, operators: bool) -> bool {
    let mut saw_number = false;
    for ch in text.chars() {
        if ch.is_ascii_digit()
            || is_spoken_digit(ch)
            || matches!(ch, '十' | '百' | '千' | '万' | '亿' | '两' | '点' | '%')
        {
            saw_number = true;
            break;
        }
    }
    if saw_number {
        return true;
    }
    operators
        && text
            .chars()
            .any(|ch| matches!(ch, '加' | '减' | '乘' | '除' | '等'))
}

#[cfg(test)]
mod tests;
