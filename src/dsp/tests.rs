use super::*;

const RATE: u32 = 16_000;

fn tone(freq: f64, amplitude: f64, count: usize) -> Vec<f32> {
    (0..count)
        .map(|i| {
            (2.0 * std::f64::consts::PI * freq * i as f64 / RATE as f64).sin() as f32
                * amplitude as f32
        })
        .collect()
}

/// RMS dBFS of a stretch of samples.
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

/// Deterministic white noise at the RMS level `dbfs`.
fn noise(dbfs: f64, count: usize) -> Vec<f32> {
    let rms = 10f64.powf(dbfs / 20.0);
    // Uniform in [−a, a] has RMS a/√3.
    let a = rms * 3f64.sqrt();
    let mut state = 0x2545_f491_4f6c_dd1du64;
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

fn concat(parts: &[Vec<f32>]) -> Vec<f32> {
    parts.iter().flatten().copied().collect()
}

#[test]
fn high_pass_response_matches_voxt() {
    let filter = HighPass::new(RATE, 80.0);
    let db = |hz: f64| 20.0 * filter.response(hz).log10();
    assert!((db(50.0) - -16.4).abs() < 0.8, "50 Hz: {}", db(50.0));
    assert!((db(60.0) - -10.4).abs() < 0.8, "60 Hz: {}", db(60.0));
    assert!((db(80.0) - -3.0).abs() < 0.4, "80 Hz: {}", db(80.0));
    assert!((db(100.0) - -0.7).abs() < 0.4, "100 Hz: {}", db(100.0));
    assert!(db(200.0) > -0.3, "200 Hz: {}", db(200.0));
}

#[test]
fn high_pass_chunked_equals_whole() {
    let mut input: Vec<f32> = Vec::new();
    input.extend(tone(100.0, 0.2, 4_000));
    input.extend(tone(440.0, 0.1, 4_000));
    input.extend(noise(-50.0, 4_000));
    for value in input.iter_mut().take(1_000) {
        *value += 0.08; // a DC offset for the first stretch
    }
    let whole = HighPass::new(RATE, 80.0).process(&input);
    for chunk in [320usize, 480, 1_600, 4_800] {
        let mut filter = HighPass::new(RATE, 80.0);
        let mut streamed = Vec::new();
        for piece in input.chunks(chunk) {
            streamed.extend(filter.process(piece));
        }
        let diff = whole
            .iter()
            .zip(&streamed)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(diff < 1e-6, "chunk {chunk}: max diff {diff}");
    }
}

#[test]
fn high_pass_removes_a_dc_offset_without_a_transient() {
    let input = vec![0.5f32; 3_200];
    let out = HighPass::new(RATE, 80.0).process(&input);
    let first = out[..320].iter().fold(0.0f32, |max, v| max.max(v.abs()));
    let all = out.iter().fold(0.0f32, |max, v| max.max(v.abs()));
    assert!(first < 1e-4, "start transient: {first}");
    assert!(all < 1e-4, "residual: {all}");
}

#[test]
fn high_pass_damps_hum_and_keeps_speech_band() {
    let hum = HighPass::new(RATE, 80.0).process(&tone(50.0, 0.1, 16_000));
    let speech_band = tone(1000.0, 0.1, 16_000);
    let kept = HighPass::new(RATE, 80.0).process(&speech_band);
    let tail = 4_000..;
    let hum_db = rms_db(&hum[tail.clone()]);
    let kept_db = rms_db(&kept[tail]);
    let expected = 20.0 * (0.1 / 2f64.sqrt()).log10();
    assert!(
        hum_db < expected - 12.0,
        "hum survived: {hum_db} vs {expected}"
    );
    assert!(
        (kept_db - expected).abs() < 0.3,
        "speech band changed: {kept_db} vs {expected}"
    );
}

#[test]
fn gain_rules_follow_voxt() {
    let params = Params::default();
    // Quiet speech is lifted toward −23 dBFS by at most +12 dB.
    assert_eq!(params.gain_for(-38.7, -66.0, -35.7), 12.0);
    assert!((params.gain_for(-30.0, -66.0, -27.0) - 7.0).abs() < 1e-9);
    // Never lift the noise floor past −50 dBFS.
    assert!((params.gain_for(-40.0, -55.0, -37.0) - 5.0).abs() < 1e-9);
    // Never ask the limiter for more than 6 dB over its −1 dBFS ceiling.
    assert!((params.gain_for(-40.0, -90.0, -0.5) - 5.5).abs() < 1e-9);
    // Loud speech is lowered to −12 dBFS by at most −6 dB.
    assert!((params.gain_for(-8.0, -60.0, -5.0) - -4.0).abs() < 1e-9);
    assert!((params.gain_for(-2.0, -60.0, 0.0) - -6.0).abs() < 1e-9);
    // In between, and within the half-dB deadband, nothing changes.
    assert_eq!(params.gain_for(-20.0, -60.0, -17.0), 0.0);
    assert_eq!(params.gain_for(-12.0, -60.0, -9.0), 0.0);
    assert_eq!(params.gain_for(-23.2, -60.0, -20.0), 0.0);
    assert_eq!(params.gain_for(-120.0, -66.0, -60.0), 0.0);
}

#[test]
fn limiter_never_exceeds_the_ceiling_and_releases() {
    let mut limiter = Limiter::new(RATE, -1.0, 50.0);
    let ceiling = 10f64.powf(-1.0 / 20.0);
    for value in [0.5f32, 0.95, 1.0, -1.0, 0.99, 0.3] {
        let out = limiter.step(value).abs() as f64;
        assert!(out <= ceiling + 1e-6, "{value} -> {out}");
    }
    // After half a second of quiet the gain is back at 1.
    let mut out = 0.0f32;
    for _ in 0..8_000 {
        out = limiter.step(0.0);
    }
    assert_eq!(out, 0.0);
    let near = limiter.step(0.05);
    assert!(
        (near - 0.05).abs() < 1e-3,
        "released gain still low: {near}"
    );
}

/// Room noise at −66 dBFS, 1.2 s of speech at −38.7 dBFS, then noise again.
fn quiet_speech_clip() -> Vec<f32> {
    let speech_amp = 10f64.powf((-38.7 + 3.01) / 20.0);
    concat(&[
        noise(-66.0, RATE as usize / 2),
        tone(300.0, speech_amp, RATE as usize + RATE as usize / 5),
        noise(-66.0, RATE as usize / 2),
    ])
}

#[test]
fn quiet_speech_is_lifted_toward_the_target() {
    let clip = quiet_speech_clip();
    let (out, report) = process_file(&clip, RATE, &Params::default());
    assert_eq!(out.len(), clip.len());
    assert!(
        (report.speech_db - -38.7).abs() < 1.0,
        "speech {}",
        report.speech_db
    );
    assert!(
        (report.floor_db - -66.0).abs() < 1.5,
        "floor {}",
        report.floor_db
    );
    assert!(
        (report.gain_db - 12.0).abs() < 0.1,
        "gain {}",
        report.gain_db
    );
    let middle = &out[RATE as usize * 3 / 5..RATE as usize * 8 / 5];
    let after = rms_db(middle);
    assert!((after - -26.7).abs() < 1.0, "speech after: {after}");
    let ceiling = 10f64.powf(-1.0 / 20.0) as f32;
    assert!(out.iter().all(|v| v.abs() <= ceiling + 1e-6));
}

#[test]
fn normal_and_loud_audio_is_left_or_lowered() {
    let params = Params::default();
    // Normal speech at −19 dBFS sits between the thresholds: no gain.
    let speech_amp = 10f64.powf((-19.0 + 3.01) / 20.0);
    let clip = concat(&[
        noise(-66.0, RATE as usize / 2),
        tone(300.0, speech_amp, RATE as usize),
        noise(-66.0, RATE as usize / 2),
    ]);
    let (out, report) = process_file(&clip, RATE, &params);
    assert_eq!(report.gain_db, 0.0, "report {report:?}");
    let filtered = HighPass::new(RATE, 80.0).process(&clip);
    let diff = out
        .iter()
        .zip(&filtered)
        .skip(800)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(diff < 1e-5, "level stage touched normal audio: {diff}");

    // Speech already over full scale is limited, never clipped.
    let loud = concat(&[
        noise(-66.0, RATE as usize / 2),
        tone(300.0, 1.4, RATE as usize),
        noise(-66.0, RATE as usize / 2),
    ]);
    let (out, report) = process_file(&loud, RATE, &params);
    assert!(report.gain_db <= 0.0, "report {report:?}");
    let ceiling = 10f64.powf(-1.0 / 20.0) as f32;
    assert!(out.iter().all(|v| v.abs() <= ceiling + 1e-6));
}

#[test]
fn no_speech_gets_no_gain() {
    let clip = noise(-66.0, RATE as usize);
    let (_out, report) = process_file(&clip, RATE, &Params::default());
    assert_eq!(report.gain_db, 0.0);
    assert_eq!(report.speech_db, MIN_DB);
    assert_eq!(report.peak_db, MIN_DB);
}

#[test]
fn hum_does_not_hide_quiet_speech_after_the_filter() {
    // −35 dBFS mains hum is louder than the speech below it.
    let hum = tone(50.0, 10f64.powf((-35.0 + 3.01) / 20.0), RATE as usize * 2);
    let speech_amp = 10f64.powf((-38.7 + 3.01) / 20.0);
    let mut clip = concat(&[hum.clone(), tone(300.0, speech_amp, RATE as usize), hum]);
    for value in clip.iter_mut() {
        *value += 0.0;
    }
    let filtered = HighPass::new(RATE, 80.0).process(&clip);
    let analysis = analyze(&filtered, RATE);
    assert!(analysis.speech, "speech lost after filtering: {analysis:?}");
    let (speech_db, _peak) = measure(&filtered, RATE, &analysis);
    assert!((speech_db - -38.7).abs() < 2.0, "speech level {speech_db}");
    let (_out, report) = process_file(&clip, RATE, &Params::default());
    assert!(report.gain_db > 0.0, "report {report:?}");
}

#[test]
fn analyze_finds_the_speech_span() {
    let clip = concat(&[
        noise(-60.0, RATE as usize),
        tone(300.0, 0.1, RATE as usize),
        noise(-60.0, RATE as usize),
    ]);
    let analysis = analyze(&clip, RATE);
    assert!(analysis.speech);
    assert_eq!(analysis.segments.len(), 1, "{analysis:?}");
    let segment = analysis.segments[0];
    let start = segment.start as f64 / RATE as f64;
    let end = segment.end as f64 / RATE as f64;
    assert!(start > 0.8 && start < 1.2, "start {start}");
    assert!(end > 1.8 && end < 2.2, "end {end}");
}

#[test]
fn process_high_passed_handles_empty_input() {
    let (out, report) = process_high_passed(&[], RATE, &Params::default());
    assert!(out.is_empty());
    assert_eq!(report.gain_db, 0.0);
    assert_eq!(report.speech_db, MIN_DB);
}

#[test]
fn digital_silence_has_no_speech_and_keeps_the_initial_floor() {
    let clip = vec![0.0f32; RATE as usize];
    let analysis = analyze(&clip, RATE);
    assert!(!analysis.speech, "{analysis:?}");
    assert_eq!(analysis.floor_db, super::energy::INIT_FLOOR_DB);
    assert_eq!(analysis.peak_db, MIN_DB);
    let (_out, report) = process_file(&clip, RATE, &Params::default());
    assert_eq!(report.gain_db, 0.0);
}

#[test]
fn stationary_noise_keeps_its_own_floor_and_is_not_speech() {
    // Flat white noise at −45 dBFS for a second: no pauses for the floor to
    // track, so the level of the noise itself is the floor.
    let clip = noise(-45.0, RATE as usize);
    let analysis = analyze(&clip, RATE);
    assert!(!analysis.speech, "noise was taken for speech: {analysis:?}");
    assert!(
        (analysis.floor_db - -45.0).abs() < 2.0,
        "floor {}",
        analysis.floor_db
    );
    let (_out, report) = process_file(&clip, RATE, &Params::default());
    assert_eq!(report.gain_db, 0.0, "{report:?}");
}

#[test]
fn measure_counts_only_frames_over_the_offset_threshold() {
    let frame = (RATE as usize * super::energy::FRAME_MS) / 1000;
    let quiet = tone(300.0, 0.01, frame * 40); // about −43 dBFS RMS
    let analysis = Analysis {
        segments: vec![Segment {
            start: 0,
            end: quiet.len(),
        }],
        speech: true,
        floor_db: -40.0,
        peak_db: -30.0,
        samples: quiet.len(),
    };
    // −43 dBFS is under floor + 6 dB: the frames do not count as speech.
    assert_eq!(measure(&quiet, RATE, &analysis), (MIN_DB, MIN_DB));

    let loud = tone(300.0, 0.1, frame * 40); // about −23 dBFS RMS
    let (speech_db, peak_db) = measure(&loud, RATE, &analysis);
    assert!((speech_db - -23.0).abs() < 0.5, "speech {speech_db}");
    assert!((peak_db - -20.0).abs() < 0.5, "peak {peak_db}");
}

#[test]
fn measure_peak_is_the_99th_percentile_not_the_loudest_click() {
    let frame = (RATE as usize * super::energy::FRAME_MS) / 1000;
    let mut clip = tone(300.0, 0.02, frame * 50); // about −41 dBFS RMS
    clip[frame * 10] = 0.9; // one loud click inside the speech
    let analysis = Analysis {
        segments: vec![Segment {
            start: 0,
            end: clip.len(),
        }],
        speech: true,
        floor_db: -50.0,
        peak_db: -20.0,
        samples: clip.len(),
    };
    let (speech_db, peak_db) = measure(&clip, RATE, &analysis);
    // The click weighted the power mean a little, but not the 99th-percentile
    // peak the gain budget is based on.
    assert!(speech_db > -42.0 && speech_db < -30.0, "speech {speech_db}");
    assert!(peak_db < -25.0, "a lone click set the peak: {peak_db}");
}

#[test]
fn process_file_honours_parameter_overrides() {
    let clip = quiet_speech_clip();
    let params = Params {
        target_db: -30.0,
        max_gain_db: 6.0,
        ..Params::default()
    };
    let (out, report) = process_file(&clip, RATE, &params);
    assert_eq!(out.len(), clip.len());
    assert!((report.gain_db - 6.0).abs() < 0.1, "{report:?}");
    let middle = &out[RATE as usize * 3 / 5..RATE as usize * 8 / 5];
    assert!((rms_db(middle) - -32.7).abs() < 1.0);
}

#[test]
fn hum_is_made_quieter_relative_to_the_speech() {
    let hum_amp = 10f64.powf((-35.0 + 3.01) / 20.0);
    let speech_amp = 10f64.powf((-38.7 + 3.01) / 20.0);
    let hum = tone(50.0, hum_amp, RATE as usize);
    let hum_rms = rms_db(&hum[RATE as usize / 2..]);
    let mut clip = hum.clone();
    clip.extend(tone(300.0, speech_amp, RATE as usize));
    clip.extend(hum);
    let (out, _report) = process_file(&clip, RATE, &Params::default());
    let after_hum = rms_db(&out[RATE as usize / 2..RATE as usize]);
    assert!(
        hum_rms - after_hum >= 10.0,
        "hum only went {hum_rms} -> {after_hum}"
    );
}
