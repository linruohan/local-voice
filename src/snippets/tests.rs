use super::*;

#[test]
fn expands_only_the_whole_trigger() {
    let mut book = SnippetBook::default();
    assert!(book.add("插入日报模板", "今日完成：\n待办："));
    assert_eq!(
        book.expand("插入日报模板。").as_deref(),
        Some("今日完成：\n待办：")
    );
    assert!(book.expand("请插入日报模板").is_none());
    assert!(book.expand("今天天气不错").is_none());
}

#[test]
fn fullwidth_triggers_match_and_controls_are_rejected() {
    let mut book = SnippetBook::default();
    assert!(book.add("插入ＨＴＭＬ", "页面模板"));
    assert_eq!(book.expand("插入HTML。").as_deref(), Some("页面模板"));
    assert!(!book.add("坏模板", "第一行\u{0007}第二行"));
    assert!(book.add("多行", "第一行\n第二行"));
}
