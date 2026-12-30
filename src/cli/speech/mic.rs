use super::{mic_event, mic_idle};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use anyhow::{bail, Result};
use local_voice::chunker;
use local_voice::gate::thresholds;
use local_voice::hotkey::KeySpec;
use local_voice::mic::SessionConfig;
use local_voice::models::Store;

use super::super::{load_dictionary, load_settings, now_millis};

/// Everything one CLI microphone session is started with.
pub(crate) struct MicArgs<'a> {
    pub(crate) store: &'a Store,
    pub(crate) lib_dir: Option<&'a Path>,
    pub(crate) device: Option<String>,
    pub(crate) language: &'a str,
    pub(crate) voiceprint: Option<PathBuf>,
    pub(crate) strictness: &'a str,
    pub(crate) threads: i32,
    pub(crate) hold_key: Option<String>,
    pub(crate) trigger: &'a str,
    pub(crate) use_vad: bool,
    pub(crate) live_preview: bool,
    pub(crate) idle_unload_seconds: u32,
}

pub(crate) fn mic_mode(args: MicArgs<'_>) -> Result<()> {
    let MicArgs {
        store,
        lib_dir,
        device,
        language,
        voiceprint,
        strictness,
        threads,
        hold_key,
        trigger,
        use_vad,
        live_preview,
        idle_unload_seconds,
    } = args;
    let limits = thresholds(strictness)?;
    let normalized = chunker::normalize_language(language);
    if let Some(path) = &voiceprint {
        if !path.is_file() {
            bail!("voiceprint file missing: {}", path.display());
        }
    }

    let mut config = SessionConfig::new(store.home().to_path_buf());
    config.lib_dir = lib_dir.map(|path| path.to_path_buf());
    config.device = device;
    config.language = normalized;
    config.threads = threads;
    config.voiceprint = voiceprint;
    config.strictness = limits;
    config.dictionary = Arc::new(RwLock::new(load_dictionary(store.home())));
    config.use_vad = use_vad;
    config.live_preview = live_preview;
    config.models_dir = store.models_dir().to_path_buf();
    let settings = load_settings(store.home());
    config.apply_settings(&settings);
    if settings.keys.long_dictation {
        config.auto_stop_silence_ms = 0;
    } else if trigger.trim().eq_ignore_ascii_case("toggle") {
        config.auto_stop_silence_ms = settings.keys.toggle_silence_ms;
    } else {
        config.auto_stop_silence_ms = 0;
    }

    let spec = match &hold_key {
        Some(value) => Some(KeySpec::parse(value)?),
        None => None,
    };

    let last_activity = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(now_millis()));
    let engine_ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let session = mic_event::start_session(
        config,
        spec.is_none(),
        std::sync::Arc::clone(&last_activity),
        std::sync::Arc::clone(&engine_ready),
    );

    let toggling = match trigger.trim().to_ascii_lowercase().as_str() {
        "toggle" => true,
        "hold" | "" => settings.keys.long_dictation,
        other => bail!("unknown trigger mode {other}; use hold or toggle"),
    } || settings.keys.long_dictation;

    let hold_to_talk = spec.is_some();
    let listener = super::mic_listen::start_listener(spec, toggling, &session)?;
    let _keep_alive = &listener;
    if hold_to_talk {
        let _ = session.warmup();
    }

    mic_idle::idle_unload_loop(&session, idle_unload_seconds, &engine_ready, &last_activity);
    Ok(())
}
