#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;

use cpui::{Options, Waker};
use cpui_desktop::{Acquired, SingleInstance, Tray};
use local_voice::config::{settings_path, Settings};
use local_voice::dictionary::Dictionary;
use local_voice::insert;
use local_voice::models::Store;

mod boot;
mod dict;
mod events;
mod hold;
mod indicator;
mod learn;
mod models;
mod recognition;
mod session;
mod shell;
mod support;
#[cfg(test)]
mod tests;
mod tray;
mod types;
mod typing;
mod update;
mod view;

use support::{
    append_history, default_import_dir, file_stamp, log_line, mic_icon, summarize_changes,
};

pub(crate) use types::*;

struct VoiceApp {
    home: PathBuf,
    settings: Settings,
    dictionary: Dictionary,
    section: Section,
    devices: Vec<String>,
    device_options: Vec<(String, String)>,
    instance: Option<SingleInstance>,
    tray: Option<Tray>,
    tray_tried: bool,
    tray_recording: Option<bool>,
    tray_paused: Option<bool>,
    tray_tooltip: Option<String>,
    tray_mode: Option<String>,
    waker: Option<Waker>,
    status: String,
    status_shown: String,
    status_history: Vec<String>,
    saved: bool,
    settings_stamp: Option<(u64, u64)>,
    dictionary_stamp: Option<(u64, u64)>,
    snippets_stamp: Option<(u64, u64)>,
    literals_stamp: Option<(u64, u64)>,
    runtime: DictationRuntime,
    typing: TypingSession,
    learn: LearnSession,
    jobs: ModelJobs,
}

fn install_panic_hook(home: &std::path::Path) {
    let log = home.join("panic.log");
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        let location = info
            .location()
            .map(|loc| format!("{}:{}", loc.file(), loc.line()))
            .unwrap_or_else(|| "<unknown>".to_string());
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|text| (*text).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic>".to_string());
        if let Some(parent) = log.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
        {
            let _ = writeln!(file, "[panic] {location}: {payload}");
        }
        let _ = writeln!(std::io::stderr(), "panic at {location}: {payload}");
    }));
}

fn main() -> Result<(), cpui::Error> {
    let home = Store::resolve(None)
        .map(|store| store.home().to_path_buf())
        .unwrap_or_else(|_| PathBuf::from("."));
    install_panic_hook(&home);
    // Typing into an administrator window (an elevated terminal, an admin
    // IDE, ...) needs the same integrity level: Windows silently drops input
    // injected from a lower one. Only relaunch through UAC when the user opted
    // in via settings; otherwise keep running unelevated and let the tray menu
    // offer a manual restart.
    let settings = Settings::load(&settings_path(&home));
    if settings.typing.auto_elevate && !insert::is_elevated() && insert::restart_elevated().is_ok()
    {
        return Ok(());
    }
    let instance = match SingleInstance::acquire(APP_ID) {
        Ok(Acquired::Held(instance)) => Some(instance),
        Ok(Acquired::Forwarded) => return Ok(()),
        Err(_) => None,
    };
    let app = VoiceApp::new(home, instance);
    cpui::run_in_background(
        Options::new("本地语音输入")
            .app_id(APP_ID)
            .icon(mic_icon(false)),
        app,
    )
}
