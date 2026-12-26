#[cfg(not(windows))]
use anyhow::bail;
use anyhow::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldEvent {
    Down,
    Up,
    RedoDown,
    RedoUp,
    Correct,
    SnippetDown,
    SnippetUp,
    RememberWord,
    TempWord,
    ForgetWord,
    CorrectLast,
}

mod keys;
mod keys_code;
mod listener;
pub use keys::KeySpec;
pub use listener::HoldListener;

#[cfg(windows)]
use windows::{
    capture_key as capture_key_windows, CORRECTION_SHORTCUT, CORRECT_LAST_PRESSED, USER_ACTIVITY,
    WORD_PRESSED, WORD_SHORTCUTS,
};

#[cfg(windows)]
mod windows;

/// SendInput events from live typing are ignored.
pub fn take_user_activity() -> bool {
    #[cfg(windows)]
    {
        USER_ACTIVITY.swap(false, std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(windows))]
    {
        false
    }
}
#[cfg(windows)]
const WM_HOLD_DOWN: u32 = 0x8000 + 21;
#[cfg(windows)]
const WM_HOLD_UP: u32 = 0x8000 + 22;
#[cfg(windows)]
const WM_REDO_DOWN: u32 = 0x8000 + 23;
#[cfg(windows)]
const WM_REDO_UP: u32 = 0x8000 + 24;
#[cfg(windows)]
const WM_CORRECT: u32 = 0x8000 + 25;
#[cfg(windows)]
const WM_SNIPPET_DOWN: u32 = 0x8000 + 26;
#[cfg(windows)]
const WM_SNIPPET_UP: u32 = 0x8000 + 27;
#[cfg(windows)]
const WM_WORD_REMEMBER: u32 = 0x8000 + 28;
#[cfg(windows)]
const WM_WORD_TEMP: u32 = 0x8000 + 29;
#[cfg(windows)]
const WM_WORD_FORGET: u32 = 0x8000 + 30;
#[cfg(windows)]
const WM_CORRECT_LAST: u32 = 0x8000 + 31;

/// Enable or disable Ctrl+Alt+F8 last-sentence correction without restarting the hook.
pub fn set_correction_shortcut(enabled: bool) {
    #[cfg(windows)]
    {
        CORRECTION_SHORTCUT.store(enabled, std::sync::atomic::Ordering::Relaxed);
        if !enabled {
            CORRECT_LAST_PRESSED.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
    }
}

/// Enable or disable Ctrl+Alt+F5/F6/F7 without restarting the hook.
pub fn set_word_shortcuts(enabled: bool) {
    #[cfg(windows)]
    {
        WORD_SHORTCUTS.store(enabled, std::sync::atomic::Ordering::Relaxed);
        if !enabled {
            WORD_PRESSED.store(0, std::sync::atomic::Ordering::Relaxed);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
    }
}

#[cfg(windows)]
pub fn capture_key(timeout: std::time::Duration) -> Result<KeySpec> {
    capture_key_windows(timeout)
}

#[cfg(not(windows))]
pub fn capture_key(_timeout: std::time::Duration) -> Result<KeySpec> {
    bail!("key capture needs Windows in this build")
}

#[cfg(test)]
mod tests;
