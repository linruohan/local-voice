use super::*;

#[test]
fn defaults_are_sane() {
    let settings = Settings::default();
    assert_eq!(settings.engine.language, "auto");
    assert!(settings.engine.use_vad);
    assert!(settings.engine.threads >= 1);
    assert!(settings.engine.live_preview);
    assert_eq!(settings.engine.idle_unload_seconds, 180);
    assert_eq!(settings.polish.number_style, "math");
    assert_eq!(settings.polish.join_letters, "known");
    assert_eq!(settings.keys.toggle_silence_ms, 0);
    assert_eq!(settings.keys.correct_key, "F9");
    assert!(settings.polish.final_punctuation);
    assert!(settings.polish.context_hotwords);
    assert!(!settings.polish.join_spaced_uppercase);
    assert!((settings.hotword_score() - 1.5).abs() < 0.01);
    assert_eq!(settings.keys.preroll_ms, 400);
    assert!(settings.engine.letter_hotwords);
    assert!(settings.typing.selection_clipboard);
    assert_eq!(settings.keys.short_hold_ms, 1_500);
    assert_eq!(settings.keys.tail_grace_ms, 800);
    assert!(settings.typing.recording_indicator);
    assert!((settings.recording_indicator_opacity() - 0.70).abs() < 0.01);
    assert!(!settings.polish.remove_fillers);
    assert!(!settings.polish.speech_repair);
    assert!(!settings.learn.word_shortcuts);
    assert!(!settings.learn.correction_shortcut);
    assert!(!settings.word_shortcut_conflict());
    let mut conflict = Settings::default();
    conflict.keys.hold_key = "F6".to_string();
    assert!(conflict.word_shortcut_conflict());
    assert_eq!(settings.engine.asr_mode, "streaming");
    assert!(settings.streaming());
    assert!(settings.engine.sound_clean);
    assert!(!settings.keys.long_dictation);
    assert!(!settings.polish.pause_precompute);
    assert!(!settings.learn.save_eval_cases);
    assert!(settings.learn.learn_skip_apps.is_empty());
    assert!(!settings.toggle_like());
    assert_eq!(settings.engine_key(), Settings::default().engine_key());
    let mut changed = settings.clone();
    changed.engine.threads = 2;
    assert_ne!(changed.engine_key(), settings.engine_key());
}

#[test]
fn grouped_settings_still_save_flat_json() {
    let text = serde_json::to_string(&Settings::default()).expect("json");
    assert!(text.contains("\"language\""));
    assert!(text.contains("\"hold_key\""));
    assert!(!text.contains("\"engine\""));
    assert!(!text.contains("\"recognition\""));
    let loaded: Settings = serde_json::from_str(r#"{"language":"zh","hold_key":"F8","threads":2}"#)
        .expect("flat json");
    assert_eq!(loaded.engine.language, "zh");
    assert_eq!(loaded.keys.hold_key, "F8");
    assert_eq!(loaded.engine.threads, 2);
}

#[test]
fn engine_key_tracks_session_fields() {
    let base = Settings::default();
    let key = base.engine_key();
    type Mutator = fn(&mut Settings);
    let mutators: &[(&str, Mutator)] = &[
        ("device", |settings| {
            settings.engine.device = "mic".to_string()
        }),
        ("language", |settings| {
            settings.engine.language = "en".to_string()
        }),
        ("threads", |settings| {
            settings.engine.threads = if settings.engine.threads == 1 { 2 } else { 1 }
        }),
        ("use_voiceprint", |settings| {
            settings.engine.use_voiceprint = true
        }),
        ("strictness", |settings| {
            settings.engine.strictness = "strict".to_string()
        }),
        ("use_vad", |settings| settings.engine.use_vad = false),
        ("live_preview", |settings| {
            settings.engine.live_preview = false
        }),
        ("number_style", |settings| {
            settings.polish.number_style = "off".to_string()
        }),
        ("join_letters", |settings| {
            settings.polish.join_letters = "off".to_string()
        }),
        ("toggle_silence_ms", |settings| {
            settings.keys.toggle_silence_ms = 1_200
        }),
        ("trigger_mode", |settings| {
            settings.keys.trigger_mode = "toggle".to_string()
        }),
        ("final_punctuation", |settings| {
            settings.polish.final_punctuation = false
        }),
        ("join_spaced_uppercase", |settings| {
            settings.polish.join_spaced_uppercase = true
        }),
        ("letter_words", |settings| {
            settings.polish.letter_words = "HTML".to_string()
        }),
        ("hotword_score", |settings| {
            settings.engine.hotword_score = 2.0
        }),
        ("preroll_ms", |settings| settings.keys.preroll_ms = 200),
        ("letter_hotwords", |settings| {
            settings.engine.letter_hotwords = false
        }),
        ("short_hold_ms", |settings| {
            settings.keys.short_hold_ms = 900
        }),
        ("tail_grace_ms", |settings| {
            settings.keys.tail_grace_ms = 400
        }),
        ("asr_mode", |settings| {
            settings.engine.asr_mode = "offline".to_string()
        }),
        ("long_dictation", |settings| {
            settings.keys.long_dictation = true
        }),
        ("pause_precompute", |settings| {
            settings.polish.pause_precompute = true
        }),
        ("sound_clean", |settings| {
            settings.engine.sound_clean = false
        }),
    ];
    for (name, mutate) in mutators {
        let mut changed = base.clone();
        mutate(&mut changed);
        assert_ne!(
            changed.engine_key(),
            key,
            "{name} should rebuild the session"
        );
    }
    let mut ignored = base.clone();
    ignored.keys.hold_key = "F6".to_string();
    ignored.typing.type_at_cursor = false;
    ignored.learn.word_shortcuts = true;
    ignored.engine.idle_unload_seconds = 60;
    assert_eq!(ignored.engine_key(), key);
}

#[test]
fn unknown_fields_fall_back() {
    let settings = Settings::load(Path::new("does-not-exist.json"));
    assert_eq!(settings.engine.strictness, "standard");
}

#[test]
fn save_roundtrip_keeps_threads() {
    let dir = std::env::temp_dir().join(format!("local-voice-settings-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("settings.json");
    let mut settings = Settings::default();
    settings.engine.threads = 3;
    settings.save(&path).expect("save");
    let loaded = Settings::load(&path);
    assert_eq!(loaded.engine.threads, 3);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_settings_are_moved_aside() {
    let dir = std::env::temp_dir().join(format!("local-voice-settings-bad-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("settings.json");
    fs::write(&path, "{not json").expect("write");
    let (settings, problem) = Settings::load_reporting(&path);
    assert_eq!(settings.engine.language, "auto");
    assert!(problem.is_some());
    assert!(!path.exists());
    assert!(dir.join("settings.json.bad").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn language_auto_means_the_main_language() {
    let mut settings = Settings::default();
    assert_eq!(settings.language_hint().as_deref(), Some("zh"));
    for value in ["auto", "AUTO", "", "  "] {
        settings.engine.language = value.to_string();
        assert_eq!(settings.language_hint().as_deref(), Some("zh"), "{value:?}");
    }
    for (value, expected) in [
        ("zh", Some("zh")),
        ("zh-CN", Some("zh")),
        ("en", Some("en")),
        ("en-US", Some("en")),
        ("ja", Some("ja")),
        ("ko", Some("ko")),
        ("yue", Some("yue")),
        ("de", None),
        ("klingon", None),
    ] {
        settings.engine.language = value.to_string();
        assert_eq!(settings.language_hint().as_deref(), expected, "{value}");
    }
    // "自动" and an explicit 中文 are the same engine: no session rebuild.
    let mut auto = Settings::default();
    auto.engine.language = "auto".to_string();
    let mut zh = Settings::default();
    zh.engine.language = "zh".to_string();
    assert_eq!(auto.engine_key(), zh.engine_key());
}

#[test]
fn sound_clean_defaults_on_for_old_settings() {
    // A settings file written before the sound stage existed still loads,
    // the switch reads as on, and the removed decoder-silence key is ignored.
    let loaded: Settings =
        serde_json::from_str(r#"{"language":"zh","conservative_tail":true}"#).expect("old json");
    assert!(loaded.engine.sound_clean);
    assert_eq!(loaded.engine.language, "zh");
    let disabled: Settings = serde_json::from_str(r#"{"sound_clean": false}"#).expect("new json");
    assert!(!disabled.engine.sound_clean);
    let saved = serde_json::to_string(&Settings::default()).expect("json");
    assert!(saved.contains("\"sound_clean\":true"));
    assert!(!saved.contains("conservative_tail"));
}

#[test]
fn model_ids_are_consistent_with_settings() {
    let mut settings = Settings::default();
    assert_eq!(settings.engine.asr_model, "sensevoice");
    assert!(settings.streaming());
    settings.engine.asr_model = "qwen3-0.6b".to_string();
    settings.models.disabled_models = vec!["qwen3-0.8b".to_string(), "x-asr".to_string()];
    settings.clamp();
    assert_eq!(settings.engine.asr_model, "qwen3-0.6b");
    assert_eq!(settings.models.disabled_models, vec!["x-asr".to_string()]);
    assert_eq!(settings.engine.asr_mode, "offline");
    assert!(!settings.streaming());
    settings.models.disabled_models.clear();
    settings.engine.asr_mode = "streaming".to_string();
    assert!(settings.streaming());
}

#[test]
fn streaming_model_is_only_needed_when_something_reads_drafts() {
    let mut settings = Settings::default();
    assert!(settings.streaming());
    assert!(settings.streaming_needed());
    settings.engine.live_preview = false;
    assert!(!settings.streaming_needed());
    settings.keys.long_dictation = true;
    assert!(settings.streaming_needed());
    settings.keys.long_dictation = false;
    settings.polish.pause_precompute = true;
    assert!(settings.streaming_needed());
    settings.polish.pause_precompute = false;
    settings.engine.asr_mode = "offline".to_string();
    settings.keys.long_dictation = true;
    assert!(!settings.streaming_needed());
}

#[test]
fn clamp_normalizes_legacy_model_names_and_xasr_state() {
    let mut settings = Settings::default();
    settings.engine.asr_model = "Qwen3-ASR 0.6B (int8)".to_string();
    settings.models.disabled_models = vec![
        "X-ASR".to_string(),
        "SenseVoice-small (int8)".to_string(),
        "bogus".to_string(),
    ];
    settings.clamp();
    assert_eq!(settings.engine.asr_model, "qwen3-0.6b");
    assert_eq!(
        settings.models.disabled_models,
        vec!["sensevoice".to_string(), "x-asr".to_string()]
    );
    assert_eq!(settings.engine.asr_mode, "offline");
    assert!(!settings.streaming());

    let mut restored = Settings::default();
    restored.engine.asr_mode = "offline".to_string();
    restored.clamp();
    assert!(restored
        .models
        .disabled_models
        .iter()
        .any(|model| model == "x-asr"));
    assert!(!restored.streaming());
}

#[test]
fn pending_deletes_are_normalized_and_survive_save_load() {
    let mut settings = Settings::default();
    settings.models.pending_deletes = vec![
        "Qwen3-ASR 0.6B (int8)".to_string(),
        "x-asr".to_string(),
        "x-asr".to_string(),
        "bogus".to_string(),
    ];
    settings.clamp();
    assert_eq!(
        settings.models.pending_deletes,
        vec!["qwen3-0.6b".to_string(), "x-asr".to_string()]
    );
    let dir = std::env::temp_dir().join(format!("local-voice-pending-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    settings.save(&path).unwrap();
    let loaded = Settings::load(&path);
    assert_eq!(
        loaded.models.pending_deletes,
        vec!["qwen3-0.6b".to_string(), "x-asr".to_string()]
    );
    let _ = std::fs::remove_dir_all(&dir);
}
