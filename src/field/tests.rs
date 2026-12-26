use super::*;

#[test]
fn nearby_window_keeps_the_caret_neighborhood() {
    let text = "前文提到秦海洋老师，后面还有别的话";
    let caret = "前文提到秦海洋".encode_utf16().count();
    let nearby = nearby_window(text, caret);
    assert!(nearby.contains("秦海洋"));
    let picked = context_terms(&nearby, &["秦海洋".to_string(), "Redis".to_string()], 8);
    assert_eq!(picked, vec!["秦海洋".to_string()]);
    assert_eq!(
        replaced_span("请打开剑客模式", "请打开健客模式", "剑客模式").as_deref(),
        Some("健客模式")
    );
    assert!(replaced_span("剑客剑客", "健客剑客", "剑客").is_none());
    let print = SpanPrint::capture("请打开剑客模式。", "剑客模式").expect("span");
    assert_eq!(
        print.extract("请打开健客模式。").as_deref(),
        Some("健客模式")
    );
    assert!(print.extract("请关闭健客模式。").is_none());
    assert!(native_document_matches("原稿", Some("原稿")).is_ok());
    assert_eq!(
        native_document_matches("原稿", Some("改过")),
        Err("原文已改动，已停止上屏")
    );
    assert_eq!(
        native_document_matches("原稿", None),
        Err("原文读不到，已停止上屏")
    );
    let mut stable = StableEdit::default();
    let start = std::time::Instant::now();
    assert!(!stable.ready("原稿", "中间态", start));
    assert!(!stable.ready(
        "原稿",
        "中间态",
        start + std::time::Duration::from_millis(200)
    ));
    assert!(stable.ready(
        "原稿",
        "中间态",
        start + std::time::Duration::from_millis(500)
    ));
    let ranked = context_terms(
        "先说 Redis，再说一遍秦海洋",
        &["Redis".to_string(), "秦海洋".to_string()],
        8,
    );
    assert_eq!(ranked, vec!["秦海洋".to_string(), "Redis".to_string()]);
}

#[test]
fn titled_names_and_span_edits_stay_local() {
    assert_eq!(
        titled_names("请秦海洋老师看一下"),
        vec!["秦海洋".to_string()]
    );
    assert_eq!(
        replaced_span("前文三点开会", "前文四点开会", "三点开会"),
        Some("四点开会".to_string())
    );
    assert_eq!(
        replaced_span("前文三点开会后面", "改了前文三点开会后面", "三点开会"),
        None
    );
    assert!(is_code_process(r"C:\Program Files\Cursor\Cursor.exe"));
    assert!(is_code_process("windsurf.exe"));
    assert!(!is_code_process("notepad.exe"));
    assert_eq!(
        titled_names("秦海洋说：先看这里"),
        vec!["秦海洋".to_string()]
    );
    assert_eq!(
        ascii_terms(&["Redis".to_string(), "秦海洋".to_string()], 4),
        vec!["Redis".to_string()]
    );
    assert_eq!(
        expected_after_typed("前文", 2, "", "开会").as_deref(),
        Some("前文开会")
    );
    assert_eq!(
        expected_after_typed("前文开会", 4, "开会", "开会。").as_deref(),
        Some("前文开会。")
    );
    assert!(expected_after_typed("前文开会", 4, "聚餐", "开会。").is_none());
    assert_eq!(expected_caret_after_typed("前文", 2, "", "开会"), Some(4));
    assert_eq!(
        expected_caret_after_typed("前文开会", 4, "开会", "开会。"),
        Some(5)
    );
}
