use super::*;

#[test]
fn short_clips_are_padded_for_asr() {
    let clip = vec![0.5f32; 8_000]; // 0.5s at 16 kHz
    let padded = padded_for_asr(&clip, 16_000);
    assert_eq!(padded.len(), 8_000 + 3_200 + 8_000);
    assert!(padded[..3_200].iter().all(|value| *value == 0.0));
    assert_eq!(&padded[3_200..11_200], &clip[..]);
    let long = vec![0.5f32; 32_000];
    assert!(matches!(padded_for_asr(&long, 16_000), Cow::Borrowed(_)));
}
