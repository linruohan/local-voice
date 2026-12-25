//! Deterministic post-process after recognition: letters, numbers, dictionary, punctuation.

use crate::dictionary::Dictionary;
use crate::letters;
use crate::literal;
use crate::numbers;
use crate::repair;

#[derive(Debug, Clone)]
pub struct PolishOptions {
    pub number_style: String,
    pub join_letters: String,
    pub final_punctuation: bool,
    pub join_spaced_uppercase: bool,
    pub letter_words: Vec<String>,
    pub letter_hotwords: bool,
    /// Drop isolated fillers such as `呃，` on the final text only.
    pub remove_fillers: bool,
    /// After an explicit correction, keep the final conclusion compared with the earlier clause.
    pub speech_repair: bool,
    /// Exact replacements applied after dictionary correction.
    pub literals: Vec<(String, String)>,
}

impl Default for PolishOptions {
    fn default() -> Self {
        Self {
            number_style: "math".to_string(),
            join_letters: "known".to_string(),
            final_punctuation: true,
            join_spaced_uppercase: false,
            letter_words: Vec::new(),
            letter_hotwords: true,
            remove_fillers: false,
            speech_repair: false,
            literals: Vec::new(),
        }
    }
}

impl PolishOptions {
    pub fn from_settings(settings: &crate::config::Settings) -> Self {
        Self {
            number_style: settings.number_style.clone(),
            join_letters: settings.join_letters.clone(),
            final_punctuation: settings.final_punctuation,
            join_spaced_uppercase: settings.join_spaced_uppercase,
            letter_words: settings.letter_word_list(),
            letter_hotwords: settings.letter_hotwords,
            remove_fillers: settings.remove_fillers,
            speech_repair: settings.speech_repair,
            literals: Vec::new(),
        }
    }

    pub fn load(home: &std::path::Path, settings: &crate::config::Settings) -> Self {
        let mut options = Self::from_settings(settings);
        options.literals =
            crate::literal::LiteralBook::load(&crate::literal::LiteralBook::path_in(home)).pairs();
        options
    }
}

pub fn polish(text: &str, dictionary: &Dictionary, options: &PolishOptions) -> String {
    polish_stage(text, dictionary, options, true)
}

/// Same pipeline as [`polish`], but a trailing spelled-letter run stays open
/// so a live draft can still grow (`M A` → `M A S`).
pub fn polish_preview(text: &str, dictionary: &Dictionary, options: &PolishOptions) -> String {
    polish_stage(text, dictionary, options, false)
}

fn polish_stage(
    text: &str,
    dictionary: &Dictionary,
    options: &PolishOptions,
    final_text: bool,
) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut extra: Vec<String> = options.letter_words.clone();
    extra.extend(dictionary.letter_terms());
    let mut text = if final_text {
        letters::join(text, &options.join_letters, &extra)
    } else {
        letters::join_preview(text, &options.join_letters, &extra)
    };
    if options.join_spaced_uppercase {
        text = if final_text {
            letters::join_spaced_uppercase(&text)
        } else {
            letters::join_spaced_uppercase_preview(&text)
        };
    }
    match options.number_style.as_str() {
        "off" => {}
        "arabic" => text = numbers::to_arabic(&text, false),
        _ => text = numbers::to_arabic(&text, true),
    }
    text = dictionary.correct(&text);
    text = literal::apply(&text, &options.literals);
    let mut text = tidy(&text);
    if final_text && options.remove_fillers {
        text = remove_isolated_fillers(&text);
    }
    if final_text && options.speech_repair {
        if let Some(repaired) = repair::retract(&text) {
            text = repaired;
        }
    }
    text
}

/// True when speech repair actually changed the finished sentence.
pub fn speech_repair_changed(raw: &str, dictionary: &Dictionary, options: &PolishOptions) -> bool {
    if !options.speech_repair || raw.trim().is_empty() {
        return false;
    }
    let mut without = options.clone();
    without.speech_repair = false;
    polish(raw, dictionary, &without) != polish(raw, dictionary, options)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polishes_stream_draft() {
        let dictionary = Dictionary::default();
        let options = PolishOptions::default();
        assert_eq!(
            polish(
                "今天天气不错， 我们下午三点开会， 记得带上 H T M L",
                &dictionary,
                &options
            ),
            "今天天气不错，我们下午3点开会，记得带上 HTML"
        );
    }

    #[test]
    fn literal_rules_run_after_dictionary_correction() {
        let dictionary = Dictionary::default();
        let mut options = PolishOptions::default();
        options.literals = vec![("本地语音".to_string(), "local-voice".to_string())];
        assert_eq!(
            polish("打开本地语音", &dictionary, &options),
            "打开local-voice"
        );
    }

    #[test]
    fn tidy_keeps_english_spaces() {
        assert_eq!(
            tidy("Please open the HTML file"),
            "Please open the HTML file"
        );
        assert_eq!(tidy("你好， 世界"), "你好，世界");
    }

    #[test]
    fn extra_letter_words_and_spaced_uppercase_join() {
        let dictionary = Dictionary::default();
        let mut options = PolishOptions::default();
        options.letter_words = vec!["XYZ".to_string()];
        assert_eq!(polish("看 X Y Z", &dictionary, &options), "看 XYZ");
        options.letter_words.clear();
        options.join_spaced_uppercase = true;
        assert_eq!(polish("看 X Y Z", &dictionary, &options), "看 XYZ");
    }

    #[test]
    fn finish_adds_a_chinese_period() {
        assert_eq!(finish_sentence("今天天气不错", true), "今天天气不错。");
        assert_eq!(finish_sentence("今天天气不错。", true), "今天天气不错。");
        assert_eq!(finish_sentence("open the file", true), "open the file");
        assert_eq!(finish_sentence("今天天气不错", false), "今天天气不错");
    }

    #[test]
    fn fillers_drop_only_as_their_own_clause() {
        assert_eq!(
            remove_isolated_fillers("呃，那个，今天下午开会"),
            "今天下午开会"
        );
        assert_eq!(remove_isolated_fillers("那个文件在桌上"), "那个文件在桌上");
        assert_eq!(remove_isolated_fillers("就是说服他"), "就是说服他");
    }

    #[test]
    fn speech_repair_runs_only_when_enabled() {
        let dictionary = Dictionary::default();
        let mut options = PolishOptions::default();
        let heard = "订在周三，不对，周四开会";
        assert_eq!(polish(heard, &dictionary, &options), heard);
        options.speech_repair = true;
        assert_eq!(polish(heard, &dictionary, &options), "订在周四开会");
        assert!(speech_repair_changed(heard, &dictionary, &options));
        assert!(!speech_repair_changed(
            "今天下午开会",
            &dictionary,
            &options
        ));
        for (input, expected) in [
            ("预算三百元，哦不对，改为五百元。", "预算500元。"),
            ("明天十一点，哦不对，改到十点半开会。", "明天10点半开会。"),
            ("折扣百分之二十，不对，是百分之三十。", "折扣30%。"),
            ("费用是280.50元，我说错了，是320.60元。", "费用是320.60元。"),
            ("明天开会不对，后天开会。", "后天开会。"),
            ("明天开会，不对，明天9点开会。", "明天9点开会。"),
            ("明天开会，不对，明天九点开会。", "明天9点开会。"),
            ("明天吃饭，不对，明天下雨。", "明天下雨。"),
            ("明天去超市，不对，明天去商店。", "明天去商店。"),
            ("明天吃饭，说错了，明天下雨。", "明天下雨。"),
            ("明天去超市，我是说，明天去商店。", "明天去商店。"),
        ] {
            assert_eq!(polish(input, &dictionary, &options), expected, "{input}");
        }
    }

    #[test]
    fn preview_leaves_a_trailing_abbreviation_open() {
        let dictionary = Dictionary::default();
        let options = PolishOptions::default();
        assert_eq!(
            polish_preview("记得带上 H T M L", &dictionary, &options),
            "记得带上 H T M L"
        );
        assert_eq!(
            polish("记得带上 H T M L", &dictionary, &options),
            "记得带上 HTML"
        );
    }
}
