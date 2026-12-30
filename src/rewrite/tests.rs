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
    let options = PolishOptions {
        literals: vec![("本地语音".to_string(), "local-voice".to_string())],
        ..PolishOptions::default()
    };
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
    let mut options = PolishOptions {
        letter_words: vec!["XYZ".to_string()],
        ..PolishOptions::default()
    };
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

#[test]
fn large_dictionary_preview_stays_within_budget() {
    let mut dictionary = Dictionary::default();
    for index in 0..500 {
        dictionary.add_term(&format!("词条{index:03}"));
        dictionary.add_variant(&format!("词条{index:03}"), &format!("错写{index:03}"));
    }
    let options = PolishOptions::default();
    let draft = "今天把错写001和错写120以及 H T M L 一起带到会议室讨论方案";
    let started = std::time::Instant::now();
    let polished = polish_preview(draft, &dictionary, &options);
    let elapsed = started.elapsed();
    assert!(polished.contains("词条001"));
    assert!(
        elapsed < std::time::Duration::from_millis(500),
        "large dictionary preview took {elapsed:?}"
    );
    let started = std::time::Instant::now();
    let again = polish_preview(draft, &dictionary, &options);
    assert_eq!(again, polished);
    assert!(
        started.elapsed() < std::time::Duration::from_millis(50),
        "cached preview took {:?}",
        started.elapsed()
    );
}
