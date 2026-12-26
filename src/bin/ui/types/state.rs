use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use local_voice::config::EngineKey;
use local_voice::hotkey::{HoldEvent, HoldListener};
use local_voice::mic::{Event, Session};

use super::super::indicator;
use super::{FieldWatch, StopNoticeGate, TypeJob};

pub(crate) struct DictationRuntime {
    pub(crate) paused: bool,
    pub(crate) session: Option<Arc<Session>>,
    pub(crate) receiver: Option<Receiver<Event>>,
    pub(crate) hotkey: Option<HoldListener>,
    pub(crate) hotkey_events: Option<Receiver<HoldEvent>>,
    pub(crate) hotkey_name: Option<String>,
    pub(crate) hotkey_retry_at: Option<Instant>,
    pub(crate) recording: bool,
    pub(crate) uipi_checked_at: Instant,
    pub(crate) uipi_warned: bool,
    pub(crate) show_indicator: bool,
    pub(crate) indicator: Option<indicator::Overlay>,
    pub(crate) mic_source: bool,
    pub(crate) ready: bool,
    pub(crate) warmup_sent: bool,
    pub(crate) partial: String,
    pub(crate) last: String,
    pub(crate) corrected: String,
    pub(crate) corrected_dirty: bool,
    pub(crate) corrected_mirror: String,
    pub(crate) engine_key: EngineKey,
    pub(crate) engine_stale: bool,
    pub(crate) last_activity: Instant,
    pub(crate) last_typed: String,
    pub(crate) last_field: Option<isize>,
    pub(crate) redo_mode: bool,
    pub(crate) snippet_mode: bool,
    pub(crate) field_watch: Option<FieldWatch>,
    pub(crate) watch_arm: Option<(Instant, isize, String)>,
    pub(crate) post_final_hint: Option<(String, String)>,
    pub(crate) post_final_until: Option<Instant>,
    pub(crate) discard_result: bool,
    pub(crate) recent_said: Vec<(String, Instant, String)>,
    pub(crate) stop_notice: StopNoticeGate,
    pub(crate) last_polish: local_voice::rewrite::PolishOptions,
    pub(crate) polish_dirty: bool,
    pub(crate) indicator_pulse: Arc<std::sync::atomic::AtomicU64>,
    pub(crate) field_watch_pulse: Arc<std::sync::atomic::AtomicU64>,
    pub(crate) stable_flush_armed: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) heartbeat: bool,
    pub(crate) heartbeat_ms: Arc<std::sync::atomic::AtomicU64>,
    pub(crate) last_file_poll: Instant,
    pub(crate) recent_scope_checked_at: Instant,
}

pub(crate) struct TypingSession {
    pub(crate) type_tx: Option<mpsc::Sender<TypeJob>>,
    pub(crate) type_rx: Option<Receiver<Result<(), String>>>,
    pub(crate) type_focus: isize,
    pub(crate) type_control: isize,
    pub(crate) type_target: Arc<(
        std::sync::atomic::AtomicIsize,
        std::sync::atomic::AtomicIsize,
    )>,
    pub(crate) type_native: Arc<Mutex<Option<(isize, String)>>>,
    pub(crate) type_generation: Arc<std::sync::atomic::AtomicU64>,
    pub(crate) live_type_ok: bool,
    pub(crate) live_draft: local_voice::stability::Draft,
}
