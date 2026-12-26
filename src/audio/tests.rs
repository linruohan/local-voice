use super::*;

#[test]
fn resamples_length_and_range() {
    let input: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.01).sin()).collect();
    let out = resample(&input, 48_000, 16_000);
    assert_eq!(out.len(), 16_000);
    assert!(out.iter().all(|value| value.is_finite()));
}

#[test]
fn streaming_resampler_matches_length() {
    let input: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.01).sin()).collect();
    let mut resampler = StreamResampler::new(48_000, 16_000);
    let mut out = Vec::new();
    for chunk in input.chunks(480) {
        out.extend(resampler.push(chunk));
    }
    assert!(out.len() >= 15_900 && out.len() <= 16_100, "{}", out.len());
    let before = out.len();
    let mut tail = Vec::new();
    resampler.flush_into(&mut tail);
    out.extend(tail);
    assert!(out.len() >= before, "{}", out.len());
    assert!(out.len() <= 16_200, "{}", out.len());
}

#[test]
fn streaming_resampler_suppresses_aliasing() {
    // 12 kHz at 48 kHz sample rate folds down to 4 kHz when decimated to
    // 16 kHz; the anti-alias filter must suppress it, while a 1 kHz tone
    // (speech band) passes nearly untouched.
    let make = |freq: f32| -> Vec<f32> {
        (0..48_000)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / 48_000.0).sin())
            .collect()
    };
    let run = |input: &[f32]| -> Vec<f32> {
        let mut resampler = StreamResampler::new(48_000, 16_000);
        let mut out = Vec::new();
        for chunk in input.chunks(480) {
            out.extend(resampler.push(chunk));
        }
        // Skip the filter's transient ramp-up.
        out.into_iter().skip(1_000).collect::<Vec<f32>>()
    };
    let peak = |samples: &[f32]| -> f32 { samples.iter().fold(0.0f32, |max, v| max.max(v.abs())) };

    let aliased = run(&make(12_000.0));
    assert!(
        peak(&aliased) < 0.1,
        "12 kHz tone should be damped, got {}",
        peak(&aliased)
    );

    let low = run(&make(1_000.0));
    assert!(
        peak(&low) > 0.9,
        "1 kHz tone should pass, got {}",
        peak(&low)
    );
}

#[test]
fn file_resample_suppresses_aliasing() {
    let make = |freq: f32| -> Vec<f32> {
        (0..48_000)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / 48_000.0).sin())
            .collect()
    };
    let peak = |samples: &[f32]| -> f32 { samples.iter().fold(0.0f32, |max, v| max.max(v.abs())) };
    let aliased = resample(&make(12_000.0), 48_000, 16_000);
    let low = resample(&make(1_000.0), 48_000, 16_000);
    assert!(
        peak(&aliased[1_000..]) < 0.15,
        "12 kHz tone should be damped, got {}",
        peak(&aliased[1_000..])
    );
    assert!(
        peak(&low[1_000..]) > 0.85,
        "1 kHz tone should pass, got {}",
        peak(&low[1_000..])
    );
}

#[test]
fn stereo_wav_mixes_to_mono() {
    let path = std::env::temp_dir().join(format!("local-voice-stereo-{}.wav", std::process::id()));
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    {
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        writer.write_sample(1000i16).unwrap();
        writer.write_sample(3000i16).unwrap();
        writer.write_sample(-2000i16).unwrap();
        writer.write_sample(0i16).unwrap();
        writer.finalize().unwrap();
    }
    let clip = read_wav(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(clip.sample_rate, 16_000);
    assert_eq!(clip.samples.len(), 2);
    assert!((clip.samples[0] - (2000.0 / 32768.0)).abs() < 1e-6);
    assert!((clip.samples[1] - (-1000.0 / 32768.0)).abs() < 1e-6);
}

#[test]
fn streaming_cubic_tracks_file_resample() {
    let input: Vec<f32> = (0..48_000)
        .map(|i| (2.0 * std::f32::consts::PI * 1_000.0 * i as f32 / 48_000.0).sin())
        .collect();
    let file = resample(&input, 48_000, 16_000);
    let mut resampler = StreamResampler::new(48_000, 16_000);
    let mut streamed = Vec::new();
    for chunk in input.chunks(480) {
        streamed.extend(resampler.push(chunk));
    }
    let mut tail = Vec::new();
    resampler.flush_into(&mut tail);
    streamed.extend(tail);
    let n = file.len().min(streamed.len()).saturating_sub(200);
    assert!(n > 1_000, "not enough overlapping samples");
    let mut worst = 0.0f32;
    for index in 200..n {
        worst = worst.max((file[index] - streamed[index]).abs());
    }
    assert!(
        worst < 0.05,
        "streaming cubic drifted from file resample by {worst}"
    );
}
