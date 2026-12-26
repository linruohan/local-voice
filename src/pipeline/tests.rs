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

fn test_tone(freq: f64, amplitude: f64, count: usize) -> Vec<f32> {
    (0..count)
        .map(|i| {
            (2.0 * std::f64::consts::PI * freq * i as f64 / 16_000.0).sin() as f32
                * amplitude as f32
        })
        .collect()
}

fn test_noise(dbfs: f64, count: usize) -> Vec<f32> {
    let a = 10f64.powf(dbfs / 20.0) * 3f64.sqrt();
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    (0..count)
        .map(|_| {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            let unit =
                ((state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64) / ((1u64 << 53) as f64);
            ((unit * 2.0 - 1.0) * a) as f32
        })
        .collect()
}

fn rms_db(samples: &[f32]) -> f64 {
    let mean = samples
        .iter()
        .map(|value| {
            let v = *value as f64;
            v * v
        })
        .sum::<f64>()
        / samples.len() as f64;
    10.0 * mean.log10()
}

#[test]
fn clean_gate_off_leaves_the_audio_alone() {
    let clip = vec![0.1f32; 16_000];
    assert!(cleaned_for_asr(&clip, 16_000, false).is_none());
}

#[test]
fn clean_gate_on_lifts_quiet_speech_toward_the_target() {
    // Room noise at −66 dBFS, 1.2 s of speech at −38.7 dBFS, noise again.
    let speech_amp = 10f64.powf((-38.7 + 3.01) / 20.0);
    let mut clip = test_noise(-66.0, 8_000);
    clip.extend(test_tone(300.0, speech_amp, 19_200));
    clip.extend(test_noise(-66.0, 8_000));
    let cleaned = cleaned_for_asr(&clip, 16_000, true).expect("cleaned");
    assert_eq!(cleaned.len(), clip.len());
    let span = 16_000 * 3 / 5..16_000 * 8 / 5;
    let before = rms_db(&clip[span.clone()]);
    let after = rms_db(&cleaned[span]);
    assert!(
        after - before > 8.0,
        "quiet speech was not lifted: {before} -> {after}"
    );
    let ceiling = 10f64.powf(-1.0 / 20.0) as f32;
    assert!(cleaned.iter().all(|value| value.abs() <= ceiling + 1e-6));
}

#[test]
fn clean_gate_on_keeps_a_normal_clip_the_same_length_and_range() {
    let clip = test_tone(440.0, 0.08, 16_000);
    let cleaned = cleaned_for_asr(&clip, 16_000, true).expect("cleaned");
    assert_eq!(cleaned.len(), clip.len());
    assert!(cleaned.iter().all(|value| value.is_finite()));
    assert!(cleaned.iter().all(|value| value.abs() <= 1.0));
}

#[test]
fn raw_under_slices_the_recorded_audio_only_inside_bounds() {
    let raw: Vec<f32> = (0..100).map(|i| i as f32).collect();
    assert_eq!(raw_under(&raw, 10, 20), Some(&raw[10..30]));
    assert_eq!(raw_under(&raw, 0, 100), Some(&raw[..]));
    assert_eq!(raw_under(&raw, 90, 10), Some(&raw[90..]));
    assert_eq!(raw_under(&raw, 90, 11), None, "past the end");
    assert_eq!(raw_under(&raw, -1, 5), None, "negative start");
    assert_eq!(
        raw_under(&raw, i32::MAX, 1),
        None,
        "start overflows the sum"
    );
    assert_eq!(raw_under(&raw, 0, usize::MAX), None);
    assert_eq!(raw_under(&[], 0, 0), Some(&[][..]));
}
