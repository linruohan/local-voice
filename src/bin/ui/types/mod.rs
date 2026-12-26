use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::Window;

pub(crate) const APP_ID: &str = "dev.cindy.LocalVoice";
pub(crate) const WINDOW: Window = Window::MAIN;

pub(crate) fn correction_id() -> Window {
    Window::named("correction")
}

mod menu;
mod section;
pub(crate) use menu::*;
pub(crate) use section::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptureTarget {
    Hold,
    Correct,
    Snippet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum BackgroundJob {
    #[default]
    Idle,
    Download,
    Import,
    Verify,
    Enroll,
    Capture,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusLevel {
    Info,
    Progress,
    Warning,
    Error,
}

#[derive(Clone, Copy)]
pub(crate) enum WordAction {
    Remember,
    Temporary,
    Forget,
}
/// Keep only the most recent characters of the recognition history, so the
/// learning diff and the UI stay fast during long sessions.
pub(crate) const MAX_HISTORY_CHARS: usize = 4_000;
/// After this much silence following a manual edit, auto-learn writes the
/// difference into the dictionary without needing the button.
pub(crate) const AUTO_LEARN_DELAY: Duration = Duration::from_secs(2);
/// Wait for the typed final to land before watching the field.
pub(crate) const FIELD_SETTLE: Duration = Duration::from_millis(800);
/// Watch a native field for a manual edit of the last utterance.
pub(crate) const FIELD_WATCH: Duration = Duration::from_secs(12);

pub(crate) enum TypeCmd {
    Reset,
    Live(String),
    Commit(String),
    Replace { previous: String, next: String },
}

pub(crate) struct TypeJob {
    pub(crate) generation: u64,
    pub(crate) command: TypeCmd,
}

#[derive(Default)]
pub(crate) struct StopNoticeGate {
    pub(crate) notified: Option<String>,
}

impl StopNoticeGate {
    pub(crate) fn session_started(&mut self) {
        self.notified = None;
    }

    pub(crate) fn allow(&mut self, message: &str, had_session: bool) -> bool {
        if !had_session || message.is_empty() {
            return false;
        }
        if self.notified.as_deref() == Some(message) {
            return false;
        }
        self.notified = Some(message.to_string());
        true
    }
}

#[derive(Clone)]
pub(crate) struct CorrectionTarget {
    pub(crate) hwnd: isize,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) native: bool,
    pub(crate) original: String,
}

pub(crate) struct FieldWatch {
    pub(crate) until: Instant,
    pub(crate) hwnd: isize,
    pub(crate) before: String,
    pub(crate) spoken: String,
    pub(crate) print: local_voice::field::SpanPrint,
    pub(crate) stable: local_voice::field::StableEdit,
}

pub(crate) enum EnrollMsg {
    Done(PathBuf, usize, usize),
    Failed(String),
}

mod fresh;
mod fresh_learn;
mod state;
mod state_jobs;
mod state_learn;
pub(crate) use state::*;
pub(crate) use state_jobs::*;
pub(crate) use state_learn::*;
