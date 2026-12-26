use super::super::vad::{pad_window, take_full_windows};
use super::super::*;

#[test]
fn config_sizes_match_c_api() {
    assert_eq!(std::mem::size_of::<RecognizerConfig>(), 608);
    assert_eq!(std::mem::size_of::<VadConfig>(), 88);
    assert_eq!(std::mem::size_of::<SpeakerConfig>(), 24);
    assert_eq!(std::mem::size_of::<OnlineRecognizerConfig>(), 272);
    assert_eq!(std::mem::size_of::<SpeechSegment>(), 24);
}

#[test]
fn offsets_are_consistent() {
    assert_eq!(SENSE_VOICE_MODEL_OFFSET + 8, SENSE_VOICE_LANGUAGE_OFFSET);
    assert_eq!(SENSE_VOICE_LANGUAGE_OFFSET + 8, SENSE_VOICE_ITN_OFFSET);
    assert!(abi_offsets_ok());
}

#[test]
fn vad_windows_keep_a_short_tail() {
    let mut pending = Vec::new();
    pending.extend_from_slice(&[1.0, 2.0, 3.0, 4.0, 5.0]);
    let mut windows = Vec::new();
    take_full_windows(&mut pending, 2, |window| windows.push(window.to_vec()));
    assert_eq!(windows, vec![vec![1.0, 2.0], vec![3.0, 4.0]]);
    assert_eq!(pending, vec![5.0]);
    pending.extend_from_slice(&[6.0, 7.0]);
    take_full_windows(&mut pending, 2, |window| windows.push(window.to_vec()));
    assert_eq!(windows[2], vec![5.0, 6.0]);
    assert_eq!(pending, vec![7.0]);
    assert!(pad_window(&mut pending, 2));
    assert_eq!(pending, vec![7.0, 0.0]);
}
