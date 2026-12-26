use std::sync::{Arc, Mutex};
use std::time::Instant;

use local_voice::config::EngineKey;

use super::{DictationRuntime, StopNoticeGate, TypingSession};

impl DictationRuntime {
    pub(crate) fn fresh() -> Self {
        Self {
            paused: false,
            session: None,
            receiver: None,
            hotkey: None,
            hotkey_events: None,
            hotkey_name: None,
            hotkey_retry_at: None,
            recording: false,
            uipi_checked_at: Instant::now(),
            uipi_warned: false,
            show_indicator: false,
            indicator: None,
            mic_source: false,
            ready: false,
            warmup_sent: false,
            partial: String::new(),
            last: String::new(),
            corrected: String::new(),
            corrected_dirty: false,
            corrected_mirror: String::new(),
            engine_key: EngineKey::default(),
            engine_stale: false,
            last_activity: Instant::now(),
            last_typed: String::new(),
            last_field: None,
            redo_mode: false,
            snippet_mode: false,
            field_watch: None,
            watch_arm: None,
            post_final_hint: None,
            post_final_until: None,
            discard_result: false,
            recent_said: Vec::new(),
            stop_notice: StopNoticeGate::default(),
            last_polish: local_voice::rewrite::PolishOptions::default(),
            polish_dirty: true,
            indicator_pulse: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            field_watch_pulse: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            stable_flush_armed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            heartbeat: false,
            heartbeat_ms: Arc::new(std::sync::atomic::AtomicU64::new(400)),
            last_file_poll: Instant::now(),
            recent_scope_checked_at: Instant::now(),
        }
    }
}

impl TypingSession {
    pub(crate) fn fresh() -> Self {
        Self {
            type_tx: None,
            type_rx: None,
            type_focus: 0,
            type_control: 0,
            type_target: Arc::new((
                std::sync::atomic::AtomicIsize::new(0),
                std::sync::atomic::AtomicIsize::new(0),
            )),
            type_native: Arc::new(Mutex::new(None)),
            type_generation: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            live_type_ok: true,
            live_draft: local_voice::stability::Draft::default(),
        }
    }
}
