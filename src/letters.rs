//! Join letters the streaming model spelled one by one.
//!
//! Chinese CJK vocabularies emit `H T M L` as separate tokens. Hotwords can
//! stop some of that; this pass is the net for whatever still arrives split.

use std::collections::HashMap;

const GLOSSARY: &[&str] = &[
    "AI", "API", "APP", "ASCII", "BIOS", "CDN", "CLI", "CPU", "CSV", "CSS", "DB", "DNS", "DVD",
    "ERP", "FAQ", "FTP", "GB", "GIF", "GPU", "GUI", "HDD", "HDMI", "HTML", "HTTP", "HTTPS", "IDE",
    "ID", "IO", "IP", "IT", "JSON", "JPG", "KB", "KVM", "LAN", "LLM", "MAC", "MB", "MP3", "MP4",
    "NAT", "NDA", "OCR", "OK", "OS", "PC", "PDF", "PHP", "PNG", "PPT", "QA", "RAM", "REST", "ROM",
    "RSS", "SDK", "SEO", "SIM", "SQL", "SSD", "SSH", "SSL", "TB", "TCP", "TLS", "TV", "UI", "UML",
    "URI", "URL", "USB", "UTF", "UUID", "UX", "VR", "VPS", "VPN", "WAN", "WIFI", "XLS", "XML",
    "YAML", "ZIP",
];

const MIXED: &[(&str, &str)] = &[
    ("wifi", "WiFi"),
    ("macos", "macOS"),
    ("github", "GitHub"),
    ("iphone", "iPhone"),
    ("ipad", "iPad"),
    ("ios", "iOS"),
    ("npm", "npm"),
    ("markdown", "Markdown"),
];

/// Glossary spellings offered to the streaming decoder as hotwords.
pub fn hotwords(extra: &[String]) -> Vec<String> {
    let mut words: Vec<String> = GLOSSARY.iter().map(|word| (*word).to_string()).collect();
    for (_, written) in MIXED {
        words.push((*written).to_string());
    }
    for word in extra {
        let trimmed = word.trim();
        if trimmed.chars().count() > 1 {
            words.push(trimmed.to_string());
        }
    }
    words.sort();
    words.dedup();
    words
}

fn canonical_table(extra: &[String]) -> HashMap<String, String> {
    let mut table = HashMap::new();
    for word in GLOSSARY {
        table.insert(word.to_ascii_lowercase(), (*word).to_string());
    }
    for (key, written) in MIXED {
        table.insert((*key).to_string(), (*written).to_string());
    }
    for word in extra {
        let trimmed = word.trim();
        if trimmed.len() > 1 && trimmed.chars().all(|ch| ch.is_ascii_alphabetic()) {
            table.insert(trimmed.to_ascii_lowercase(), trimmed.to_string());
        }
    }
    table
}

fn is_letter(ch: char) -> bool {
    ch.is_ascii_alphabetic()
}

fn is_word_char(ch: Option<char>) -> bool {
    ch.map(|value| value.is_ascii_alphanumeric() || value == '_')
        .unwrap_or(false)
}

/// Join spaced single letters. `mode` is `off`, `known` or `always`.
pub fn join(text: &str, mode: &str, extra: &[String]) -> String {
    join_stage(text, mode, extra, true)
}

/// Live drafts keep a trailing spelled run open, because the next partial
/// may still add letters (`M A` → `M A S`).
pub fn join_preview(text: &str, mode: &str, extra: &[String]) -> String {
    join_stage(text, mode, extra, false)
}

fn join_stage(text: &str, mode: &str, extra: &[String], final_text: bool) -> String {
    if text.is_empty() || mode == "off" {
        return text.to_string();
    }
    let table = canonical_table(extra);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < chars.len() {
        if let Some((end, letters)) = spelled_run(&chars, index) {
            if !final_text && trailing_open(&chars, end) {
                out.extend(chars[index..end].iter());
                index = end;
                continue;
            }
            let joined: String = letters.iter().collect();
            let key = joined.to_ascii_lowercase();
            let replacement = if mode == "always" {
                Some(joined)
            } else {
                table.get(&key).cloned()
            };
            if let Some(value) = replacement {
                out.push_str(&value);
            } else {
                out.extend(chars[index..end].iter());
            }
            index = end;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn trailing_open(chars: &[char], end: usize) -> bool {
    chars[end..].iter().all(|ch| ch.is_whitespace())
}

/// Whether a correction only joins letters the model spelled one by one.
pub fn abbreviation_pair(original: &str, replacement: &str) -> bool {
    let original = original.trim();
    let replacement = replacement.trim();
    if original.is_empty() || replacement.is_empty() {
        return false;
    }
    if !replacement.chars().all(|ch| ch.is_ascii_alphabetic()) || replacement.chars().count() < 2 {
        return false;
    }
    let mut letters = Vec::new();
    let mut saw_space = false;
    let mut prev_letter = false;
    for ch in original.chars() {
        if ch.is_ascii_alphabetic() {
            if prev_letter {
                return false;
            }
            letters.push(ch);
            prev_letter = true;
        } else if ch == ' ' || ch == '\t' {
            saw_space = true;
            prev_letter = false;
        } else {
            return false;
        }
    }
    if !saw_space || letters.len() < 2 {
        return false;
    }
    let joined: String = letters.into_iter().collect();
    joined.eq_ignore_ascii_case(replacement)
}

fn spelled_run(chars: &[char], start: usize) -> Option<(usize, Vec<char>)> {
    if !is_letter(chars[start]) {
        return None;
    }
    if is_word_char(if start == 0 {
        None
    } else {
        Some(chars[start - 1])
    }) {
        return None;
    }
    let mut letters = vec![chars[start]];
    let mut index = start + 1;
    loop {
        let mut cursor = index;
        let mut spaces = 0usize;
        while cursor < chars.len() && (chars[cursor] == ' ' || chars[cursor] == '\t') {
            spaces += 1;
            cursor += 1;
        }
        if spaces == 0 || cursor >= chars.len() || !is_letter(chars[cursor]) {
            break;
        }
        // A following letter+digit/underscore is a word, not another spelled letter.
        let after = chars.get(cursor + 1).copied();
        if after
            .map(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            .unwrap_or(false)
        {
            break;
        }
        letters.push(chars[cursor]);
        index = cursor + 1;
    }
    if letters.len() < 2 {
        return None;
    }
    if is_word_char(chars.get(index).copied()) {
        return None;
    }
    Some((index, letters))
}

/// Join leftover spaced capitals such as `X Y Z` into `XYZ`.
pub fn join_spaced_uppercase(text: &str) -> String {
    join_spaced_uppercase_stage(text, true)
}

pub fn join_spaced_uppercase_preview(text: &str) -> String {
    join_spaced_uppercase_stage(text, false)
}

fn join_spaced_uppercase_stage(text: &str, final_text: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < chars.len() {
        if let Some((end, letters)) = spelled_run(&chars, index) {
            if letters.iter().all(|ch| ch.is_ascii_uppercase()) {
                if !final_text && trailing_open(&chars, end) {
                    out.extend(chars[index..end].iter());
                } else {
                    for letter in letters {
                        out.push(letter);
                    }
                }
                index = end;
                continue;
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_known_spelled_letters() {
        assert_eq!(
            join("我用 H T M L 写页面", "known", &[]),
            "我用 HTML 写页面"
        );
        assert_eq!(
            join("调用 A P I 返回 S N", "known", &[]),
            "调用 API 返回 S N"
        );
        assert_eq!(join("打开 P D F 文件", "known", &[]), "打开 PDF 文件");
        assert_eq!(join("连接 W I F I", "known", &[]), "连接 WiFi");
        assert_eq!(join("用 G I T H U B", "known", &[]), "用 GitHub");
    }

    #[test]
    fn unknown_runs_stay_unless_always() {
        assert_eq!(join("X Y Z 三个未知", "known", &[]), "X Y Z 三个未知");
        assert_eq!(join("A B 选项", "known", &[]), "A B 选项");
        assert_eq!(join("X Y Z 三个未知", "always", &[]), "XYZ 三个未知");
        assert_eq!(join("A B 选项", "always", &[]), "AB 选项");
        assert_eq!(
            join("我用 H T M L 写页面", "off", &[]),
            "我用 H T M L 写页面"
        );
    }

    #[test]
    fn hotwords_include_glossary_and_extra_terms() {
        let words = hotwords(&["Kubernetes".to_string(), "A".to_string()]);
        assert!(words.iter().any(|word| word == "HTML"));
        assert!(words.iter().any(|word| word == "GitHub"));
        assert!(words.iter().any(|word| word == "Kubernetes"));
        assert!(!words.iter().any(|word| word == "A"));
    }

    #[test]
    fn extra_words_extend_the_table() {
        assert_eq!(
            join("用 K V M 跑虚拟机", "known", &["KVM".to_string()]),
            "用 KVM 跑虚拟机"
        );
        assert_eq!(
            join("Please open the HTML file", "known", &[]),
            "Please open the HTML file"
        );
        assert_eq!(join("H.T.M.L", "known", &[]), "H.T.M.L");
    }

    #[test]
    fn spaced_uppercase_joins_without_touching_mixed_case() {
        assert_eq!(join_spaced_uppercase("X Y Z 三个未知"), "XYZ 三个未知");
        assert_eq!(join_spaced_uppercase("A B c"), "A B c");
        assert_eq!(
            join_spaced_uppercase("Please open the HTML file"),
            "Please open the HTML file"
        );
    }

    #[test]
    fn preview_keeps_a_trailing_spelled_run_open() {
        assert_eq!(join_preview("我用 H T M L", "known", &[]), "我用 H T M L");
        assert_eq!(join("我用 H T M L", "known", &[]), "我用 HTML");
        assert_eq!(
            join_preview("我用 H T M L 写页面", "known", &[]),
            "我用 HTML 写页面"
        );
        assert_eq!(join_spaced_uppercase_preview("看 X Y Z"), "看 X Y Z");
        assert_eq!(join_spaced_uppercase("看 X Y Z"), "看 XYZ");
    }

    #[test]
    fn abbreviation_pair_detects_spelled_letters() {
        assert!(abbreviation_pair("H T M L", "HTML"));
        assert!(abbreviation_pair("w i f i", "WiFi"));
        assert!(!abbreviation_pair("HTML", "HTML"));
        assert!(!abbreviation_pair("H T M L", "HyperText"));
        assert!(!abbreviation_pair("杰森", "JSON"));
    }
}
