use super::*;

#[test]
fn cosine_is_one_for_same_direction() {
    let a = vec![1.0, 2.0, 3.0];
    assert!((cosine(&a, &a) - 1.0).abs() < 1e-6);
    assert!(cosine(&a, &[-1.0, -2.0, -3.0]) < -0.99);
}

#[test]
fn threshold_table_matches_defaults() {
    assert_eq!(thresholds("standard").unwrap().threshold, 0.5);
    assert_eq!(thresholds("relaxed").unwrap().threshold, 0.42);
    assert_eq!(thresholds("strict").unwrap().continue_threshold, 0.45);
    assert!(thresholds("loose").is_err());
}

#[test]
fn short_clips_skip_the_voiceprint_gate() {
    let rate = 16_000u32;
    let tiny = vec![0.1f32; rate as usize / 10];
    assert!(!enough_speech_for_gate(&tiny, rate));
    let short = vec![0.1f32; rate as usize / 2];
    assert!(enough_speech_for_gate(&short, rate));
    let long = vec![0.1f32; rate as usize * 2];
    assert!(enough_speech_for_gate(&long, rate));
    // Silence padding must not make an empty clip look like speech.
    let mut padded = vec![0.0f32; rate as usize];
    padded[..rate as usize / 10].copy_from_slice(&vec![0.1f32; rate as usize / 10]);
    assert!(!enough_speech_for_gate(&padded, rate));
}

#[test]
fn merge_short_neighbors_joins_only_tiny_gaps() {
    let rate = 16_000u32;
    let clips = vec![
        SpeechClip {
            start: 0,
            samples: vec![0.1; 8_000],
        },
        SpeechClip {
            start: 8_000 + 3_200,
            samples: vec![0.2; 24_000],
        },
        SpeechClip {
            start: 8_000 + 3_200 + 24_000 + 16_000,
            samples: vec![0.3; 4_000],
        },
    ];
    let merged = merge_short_neighbors(clips, rate);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].start, 0);
    assert_eq!(merged[0].samples.len(), 32_000 + 3_200);
    assert!(merged[0].samples[8_000..8_000 + 3_200]
        .iter()
        .all(|sample| *sample == 0.0));
    assert_eq!(
        merged[0].start + merged[0].samples.len() as i32,
        8_000 + 3_200 + 24_000
    );
    assert_eq!(merged[1].samples.len(), 4_000);
}
