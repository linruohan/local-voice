//! Recognition-accuracy regression with the real SenseVoice model and the
//! silero VAD. Ignored by default: needs the installed models and the test
//! recording `sample.wav` in the app's data directory.
//!
//! ```text
//! PowerShell: $env:LV_TEST_HOME="$env:APPDATA\local-voice"
//!             cargo test --test accuracy -- --ignored --nocapture
//! ```
//!
//! `sample.wav` holds three sentences at about −10 dBFS, 7.25 s:
//! “今天天气不错。”“我们下午3点开会。”“记得带上笔记本、电脑。”
//! Without `LV_TEST_HOME` every test prints a skip note and passes.

use std::f32::consts::PI;
use std::path::{Path, PathBuf};

use local_voice::audio::{read_wav, to_target_rate, TARGET_RATE};
use local_voice::gate::thresholds;
use local_voice::models::Store;
use local_voice::pipeline::{Engine, EngineOptions};

const EXPECTED: &str = "今天天气不错。我们下午3点开会。记得带上笔记本、电脑。";

fn test_home() -> Option<PathBuf> {
    match std::env::var_os("LV_TEST_HOME") {
        Some(value) if !value.is_empty() => Some(PathBuf::from(value)),
        _ => {
            eprintln!(
                "skipped: set LV_TEST_HOME to the local-voice data directory (models + sample.wav)"
            );
            None
        }
    }
}

fn sample(home: &Path) -> Vec<f32> {
    let clip = read_wav(&home.join("sample.wav")).expect("sample.wav in LV_TEST_HOME");
    to_target_rate(clip)
}

/// File-transcribe `samples` with the settings' sound-cleaning switch either
/// way: the whole clip goes through the engine's VAD (silero) and SenseVoice.
fn transcribe(home: &Path, samples: &[f32], clean: bool) -> String {
    let store = Store::with_models_dir(home.to_path_buf(), home.join("models"));
    let mut engine = Engine::new(EngineOptions {
        lib_dir: None,
        store: &store,
        language: Some("zh"),
        threads: 4,
        need_vad: true,
        need_speaker: false,
        need_asr: true,
        asr_model: "sensevoice",
        disabled_asr_models: &[],
        clean,
    })
    .expect("engine loads the installed models");
    let limits = thresholds("standard").expect("standard thresholds");
    engine
        .transcribe(samples, TARGET_RATE, true, None, limits)
        .expect("transcription")
        .text
}

fn attenuate(samples: &[f32], db: f32) -> Vec<f32> {
    let gain = 10f32.powf(db / 20.0);
    samples.iter().map(|value| value * gain).collect()
}

/// Add a 50 Hz mains hum (with its 100 Hz harmonic) at the given RMS level.
fn add_hum(samples: &[f32], dbfs: f32) -> Vec<f32> {
    // A sine of amplitude a has RMS a/√2.
    let amplitude = 10f32.powf(dbfs / 20.0) * 2f32.sqrt();
    samples
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let t = 2.0 * PI * 50.0 * i as f32 / TARGET_RATE as f32;
            value + amplitude * 0.9 * t.sin() + amplitude * 0.25 * (2.0 * t).sin()
        })
        .collect()
}

#[test]
#[ignore = "needs models: set LV_TEST_HOME"]
fn clean_speech_transcribes_exactly() {
    let Some(home) = test_home() else {
        return;
    };
    let samples = sample(&home);
    let text = transcribe(&home, &samples, true);
    assert_eq!(text, EXPECTED);
}

#[test]
#[ignore = "needs models: set LV_TEST_HOME"]
fn quiet_speech_is_recognized_with_sound_cleaning() {
    let Some(home) = test_home() else {
        return;
    };
    let quiet = attenuate(&sample(&home), -25.0);
    let cleaned = transcribe(&home, &quiet, true);
    let raw = transcribe(&home, &quiet, false);
    println!("quiet + cleaning: {cleaned}");
    println!("quiet raw      : {raw}");
    assert!(cleaned.contains("今天天气不错"), "{cleaned}");
    assert!(cleaned.contains("我们下午3点开会"), "{cleaned}");
    assert_ne!(cleaned, raw);
}

#[test]
#[ignore = "needs models: set LV_TEST_HOME"]
fn speech_under_mains_hum_is_recognized_with_sound_cleaning() {
    let Some(home) = test_home() else {
        return;
    };
    let noisy = add_hum(&sample(&home), -35.0);
    let cleaned = transcribe(&home, &noisy, true);
    let raw = transcribe(&home, &noisy, false);
    println!("hum + cleaning: {cleaned}");
    println!("hum raw       : {raw}");
    assert!(cleaned.contains("今天天气不错"), "{cleaned}");
    assert!(cleaned.contains("我们下午3点开会"), "{cleaned}");
}

/// Thresholds and language settings the app defaults to still give the
/// expected sentence when the clip is clean, so a settings change that
/// breaks dictation shows up here.
#[test]
#[ignore = "needs models: set LV_TEST_HOME"]
fn default_settings_transcribe_the_sample() {
    let Some(home) = test_home() else {
        return;
    };
    let settings = local_voice::config::Settings::default();
    assert_eq!(settings.language_hint().as_deref(), Some("zh"));
    assert!(settings.engine.sound_clean);
    assert_eq!(settings.engine.asr_mode, "streaming");
    let samples = sample(&home);
    let text = transcribe(&home, &samples, settings.engine.sound_clean);
    assert_eq!(text, EXPECTED);
}

/// The voiceprint gate always reads the raw audio: cleaning the copy sent to
/// the recognizer must not change the speaker scores (and so near the
/// threshold, who is accepted).
#[test]
#[ignore = "needs models: set LV_TEST_HOME"]
fn voiceprint_scores_do_not_depend_on_sound_cleaning() {
    let Some(home) = test_home() else {
        return;
    };
    let path = home.join("voiceprint.json");
    if !path.is_file() {
        eprintln!("skipped: no voiceprint.json in LV_TEST_HOME");
        return;
    }
    let samples = sample(&home);
    let scores = |clean: bool| -> Vec<f32> {
        let store = Store::with_models_dir(home.clone(), home.join("models"));
        let mut engine = Engine::new(EngineOptions {
            lib_dir: None,
            store: &store,
            language: Some("zh"),
            threads: 4,
            need_vad: true,
            need_speaker: true,
            need_asr: true,
            asr_model: "sensevoice",
            disabled_asr_models: &[],
            clean,
        })
        .expect("engine loads the installed models");
        let print = local_voice::gate::Voiceprint::load(&path).expect("voiceprint.json");
        let limits = thresholds("standard").expect("standard thresholds");
        engine
            .transcribe(&samples, TARGET_RATE, true, Some(&print), limits)
            .expect("transcription")
            .segments
            .iter()
            .map(|segment| segment.speaker_score.unwrap_or(0.0))
            .collect()
    };
    let cleaned = scores(true);
    let raw = scores(false);
    println!("scores clean={cleaned:?} raw={raw:?}");
    assert_eq!(cleaned.len(), raw.len());
    assert!(!cleaned.is_empty());
    for (a, b) in cleaned.iter().zip(raw.iter()) {
        assert!(
            (a - b).abs() < 1e-4,
            "gate must hear the raw audio: {a} vs {b}"
        );
    }
}
