use super::{polish, Dictionary, PolishOptions};

/// True when speech repair actually changed the finished sentence.
pub fn speech_repair_changed(raw: &str, dictionary: &Dictionary, options: &PolishOptions) -> bool {
    if !options.speech_repair || raw.trim().is_empty() {
        return false;
    }
    let mut without = options.clone();
    without.speech_repair = false;
    let base = polish(raw, dictionary, &without);
    crate::repair::retract(&base).is_some_and(|repaired| repaired != base)
}

/// Drop a filler only when it is its own comma-separated clause.
/// `那个文件` and `就是说服他` stay untouched.
pub fn remove_isolated_fillers(text: &str) -> String {
    let mut result = String::new();
    for part in text.split_inclusive(['，', ',']) {
        if part.ends_with(['，', ','])
            && matches!(
                part.trim_end_matches(['，', ',']).trim(),
                "呃" | "嗯" | "那个" | "就是说"
            )
        {
            continue;
        }
        result.push_str(part);
    }
    let trimmed = result.trim();
    if trimmed.is_empty() {
        text.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Add a Chinese full stop when a finished sentence ends on a Han character.
pub fn finish_sentence(text: &str, enabled: bool) -> String {
    let text = text.trim();
    if !enabled || text.is_empty() {
        return text.to_string();
    }
    let last = text.chars().last().unwrap_or(' ');
    if ('\u{3400}'..='\u{9fff}').contains(&last) {
        format!("{text}。")
    } else {
        text.to_string()
    }
}

/// Collapse the extra spaces streaming models leave around Chinese punctuation.
pub fn tidy(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if is_cjk_punct(ch) {
            out.push(ch);
            index += 1;
            while index < chars.len() && chars[index] == ' ' {
                index += 1;
            }
            continue;
        }
        if ch == ' ' {
            let prev = out.chars().last();
            let next = chars.get(index + 1).copied();
            if prev.map(is_cjk_or_punct).unwrap_or(false)
                && next.map(is_cjk_or_punct).unwrap_or(false)
            {
                index += 1;
                continue;
            }
        }
        out.push(ch);
        index += 1;
    }
    out.trim().to_string()
}

fn is_cjk_punct(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。' | '！' | '？' | '、' | '；' | '：' | '》' | '」' | '』'
    )
}

fn is_cjk_or_punct(ch: char) -> bool {
    is_cjk_punct(ch) || ('\u{3400}'..='\u{9fff}').contains(&ch)
}
