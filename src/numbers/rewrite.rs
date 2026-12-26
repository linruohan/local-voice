use super::{alias, is_spoken_digit, take_while};

pub(super) fn tighten_spaced(text: &str) -> String {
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

pub(super) fn unalias(text: &str) -> String {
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
