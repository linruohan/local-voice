fn is_cjk(value: char) -> bool {
    matches!(value as u32,
        0x3000..=0x303F
        | 0x3040..=0x30FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xAC00..=0xD7AF
        | 0xFF00..=0xFFEF
    )
}

fn is_join_punct(value: char) -> bool {
    is_cjk_punct(value) || matches!(value, ',' | '.' | '!' | '?' | ';' | ':')
}

fn is_cjk_punct(value: char) -> bool {
    matches!(value, '，' | '。' | '！' | '？' | '、' | '；' | '：')
}

pub fn join_pieces(pieces: &[String]) -> String {
    let capacity = pieces.iter().map(|piece| piece.len()).sum::<usize>() + pieces.len();
    let mut out = String::with_capacity(capacity);

    for piece in pieces {
        let trimmed = piece.trim();
        if trimmed.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str(trimmed);
            continue;
        }

        let mut rest = trimmed;
        // Adjacent windows often both emit the sentence stop that sits on
        // the cut, which showed up as "流程。。第二段" on long files.
        while let (Some(left), Some(right)) = (out.chars().last(), rest.chars().next()) {
            if left == right && is_join_punct(left) {
                rest = rest[right.len_utf8()..].trim_start();
            } else {
                break;
            }
        }
        if rest.is_empty() {
            continue;
        }

        let needs_space = match (out.chars().last(), rest.chars().next()) {
            (Some(left), Some(right)) => !is_cjk(left) && !is_cjk(right),
            _ => false,
        };
        if needs_space {
            out.push(' ');
        }
        out.push_str(rest);
    }

    out
}

pub fn clean_text(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(open) = rest.find("<|") {
        stripped.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        match after_open.find("|>") {
            Some(close) => rest = &after_open[close + 2..],
            None => {
                rest = "";
                break;
            }
        }
    }
    stripped.push_str(rest);

    let mut collapsed = String::with_capacity(stripped.len());
    let mut last_space = false;
    let mut last_punct = None;
    for value in stripped.chars() {
        if value.is_whitespace() {
            if !last_space {
                collapsed.push(' ');
                last_space = true;
            }
            last_punct = None;
        } else if is_cjk_punct(value) && last_punct == Some(value) {
            continue;
        } else {
            collapsed.push(value);
            last_space = false;
            last_punct = if is_cjk_punct(value) {
                Some(value)
            } else {
                None
            };
        }
    }

    let trimmed = collapsed.trim();
    if trimmed.len() == collapsed.len() {
        collapsed
    } else {
        trimmed.to_string()
    }
}

pub fn normalize_language(language: &str) -> Option<String> {
    let value = language.trim().to_ascii_lowercase();
    if value.is_empty() || value == "auto" {
        return None;
    }
    let head = value.split(['-', '_']).next().unwrap_or("").to_string();
    match head.as_str() {
        "zh" | "en" | "ja" | "ko" | "yue" => Some(head),
        _ => None,
    }
}
