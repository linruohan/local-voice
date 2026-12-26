use super::*;
use cpui_test::{Harness, Setup};

pub(super) fn temp_home(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("local-voice-ui-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

pub(super) fn harness(tag: &str) -> Harness<VoiceApp> {
    Harness::with(
        Setup::new().size(920, 700),
        VoiceApp::new(temp_home(tag), None),
    )
}

mod nav;
mod pages;
mod persist;
mod tray;
