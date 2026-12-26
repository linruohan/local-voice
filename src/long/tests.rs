use super::*;

#[test]
fn pause_split_needs_length_speech_and_quiet() {
    let sec = SAMPLE_RATE;
    assert!(!accept_pause(7 * sec, true, 1600));
    assert!(!accept_pause(8 * sec, true, 479));
    assert!(!accept_pause(8 * sec, false, 1200));
    assert!(accept_pause(8 * sec, true, 480));
    assert!(accept_pause(20 * sec, false, 0));
    let mut state = LongState::new(true);
    state.observe(&vec![0.1; 8 * sec]);
    state.observe(&vec![0.0; SAMPLE_RATE / 2]);
    assert!(!state.should_split("今天开会", false));
    assert!(state.should_split("今天开会", true));
    let mut stuck = LongState::new(true);
    stuck.observe(&vec![0.1; 20 * sec]);
    assert!(stuck.should_split("今天开会", false));
}

#[test]
fn committed_segments_keep_ascii_spacing() {
    let mut text = String::new();
    append_segment(&mut text, "hello");
    append_segment(&mut text, "world");
    append_segment(&mut text, "今天");
    assert_eq!(text, "hello world今天");
}
