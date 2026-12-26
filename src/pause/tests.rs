use super::*;

fn ready() -> Pause {
    let mut state = Pause::default();
    for index in 0..20 {
        state.observe(&[0.0; 640], index == 0, "原稿", false, || "定稿".into());
    }
    assert_eq!(
        state.candidate.as_ref().map(|draft| draft.text.as_str()),
        Some("定稿")
    );
    state
}

#[test]
fn reuse_requires_the_same_raw_text() {
    let mut state = ready();
    assert_eq!(state.take("原稿").as_deref(), Some("定稿"));
    assert!(state.take("原稿").is_none());
    assert!(ready().take("原稿。").is_none());
    assert!(Pause::default().take("原稿").is_none());
}

#[test]
fn resume_or_revision_discards_the_draft() {
    let mut state = ready();
    state.observe(&[0.2; 160], false, "原稿", false, || panic!("premature"));
    assert!(state.take("原稿").is_none());

    let mut state = ready();
    state.observe(&[0.0; 640], true, "新稿", false, || panic!("premature"));
    assert!(state.take("原稿").is_none());

    let mut state = ready();
    for index in 0..12 {
        state.observe(&[0.0; 640], index == 0, "新稿", false, || "新稿。".into());
    }
    assert_eq!(state.take("新稿").as_deref(), Some("新稿。"));
}

#[test]
fn empty_oversized_or_finishing_drafts_are_skipped() {
    for (raw, ending) in [
        (String::new(), false),
        ("文".repeat(400), false),
        ("短句".into(), true),
    ] {
        Pause::default().observe(&[0.0; QUIET_SAMPLES], false, &raw, ending, || {
            panic!("unexpected work")
        });
    }
}
