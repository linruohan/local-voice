use super::*;

#[test]
fn appends_immediately_and_waits_on_rewrites() {
    let mut draft = Draft::default();
    let t0 = Instant::now();
    assert_eq!(draft.observe("今天", t0).as_deref(), Some("今天"));
    assert_eq!(draft.observe("今天天气", t0).as_deref(), Some("今天天气"));
    assert!(draft.observe("今天天晴", t0).is_none());
    assert!(draft.pending());
    assert!(draft.flush(t0 + Duration::from_millis(200)).is_none());
    assert_eq!(
        draft.flush(t0 + Duration::from_millis(550)).as_deref(),
        Some("今天天晴")
    );
    assert_eq!(draft.commit("今天天气不错。"), "今天天气不错。");
    assert!(!draft.pending());
}
