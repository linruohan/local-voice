use super::*;

#[test]
fn empty_text_is_a_no_op() {
    assert_eq!(type_text("").unwrap_or(0), 0);
}

#[test]
fn edit_plan_keeps_the_shared_prefix() {
    assert_eq!(edit_plan("今天", "今天天气"), (0, "天气".to_string()));
    assert_eq!(
        edit_plan("今天天气", "今天天气不错。"),
        (0, "不错。".to_string())
    );
    assert_eq!(edit_plan("三点", "3点"), (2, "3点".to_string()));
    assert_eq!(edit_plan("HTML", "HTML"), (0, String::new()));
}

#[test]
fn complex_unicode_rewrites_are_refused() {
    let error = replace_typed("你好😀", "你好😃").unwrap_err();
    assert!(error.to_string().contains("无法安全修订"));
    assert!(!unsafe_rewrite_char('今'));
    assert!(unsafe_rewrite_char('😀'));
    assert!(unsafe_rewrite_char('\u{200B}'));
    assert!(unsafe_rewrite_char('\u{0301}'));
    assert_eq!(sanitize_typed("e\u{0301}"), "é");
    assert!(refuse_typed_len(&"字".repeat(MAX_TYPED_UTF16 + 1)).is_err());
    assert!(refuse_typed_len("今天开会").is_ok());
}

#[test]
fn sanitize_turns_controls_into_spaces() {
    assert_eq!(sanitize_typed("你好\u{0007}世界"), "你好 世界");
    assert_eq!(sanitize_typed("一行\n二行"), "一行\n二行");
}

#[test]
fn unread_or_changed_focus_stops_typing() {
    assert!(target_matches(10, 20, 10, 20));
    assert!(!target_matches(0, 20, 10, 20));
    assert!(!target_matches(10, 0, 10, 20));
    assert!(!target_matches(10, 20, 0, 20));
    assert!(!target_matches(10, 20, 10, 0));
    assert!(!target_matches(10, 20, 11, 20));
    assert!(!target_matches(10, 20, 10, 21));
    assert!(!target_still_focused(0, 20));
    assert!(!target_still_focused(10, 0));
}
