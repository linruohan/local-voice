use super::*;

#[test]
fn short_words_accept_names_and_reject_sentences() {
    assert!(is_short_word("秦海洋"));
    assert!(is_short_word("Silero"));
    assert!(is_short_word("GPT-4"));
    assert!(!is_short_word("今"));
    assert!(!is_short_word("今天天气不错。"));
    assert!(!is_short_word("hello world"));
    assert!(!is_short_word("user@example.com"));
    assert!(!is_short_word("12345"));
    assert!(!is_short_word("A12345"));
}

#[test]
fn temporary_words_expire_and_stay_in_one_app() {
    let mut words = TempWords::default();
    let now = Instant::now();
    words.remember("notepad.exe", "Silero", now);
    words.remember("notepad.exe", "Silero", now);
    assert_eq!(words.active("notepad.exe", now), ["Silero"]);
    assert!(words.active("notepad.exe", now + TEMP_TTL).is_empty());
    words.remember("notepad.exe", "Sherpa", now);
    assert!(words.active("chrome.exe", now).is_empty());
    assert!(words.active("notepad.exe", now).is_empty());
}

#[test]
fn forget_removes_only_the_named_temporary_word() {
    let mut words = TempWords::default();
    let now = Instant::now();
    words.remember("code.exe", "Campplus", now);
    words.remember("code.exe", "Silero", now);
    assert!(words.forget("Silero"));
    assert_eq!(words.active("code.exe", now), ["Campplus"]);
    assert!(!words.forget("missing"));
}
