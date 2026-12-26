use anyhow::{bail, Result};

/// Maximum UTF-16 units accepted for one injected utterance.
pub const MAX_TYPED_UTF16: usize = 4096;

pub fn type_text(text: &str) -> Result<usize> {
    let text = sanitize_typed(text);
    if text.is_empty() {
        return Ok(0);
    }
    refuse_typed_len(&text)?;
    refuse_single_line(&text)?;
    refuse_if_modifiers_held()?;
    refuse_unsafe_target()?;
    platform::type_text(&text)
}

mod refuse;
pub use refuse::ime_composing;
pub use refuse::modifiers_held;
use refuse::{
    refuse_if_modifiers_held, refuse_single_line, refuse_typed_len, refuse_unsafe_target,
};

mod plan;
use plan::unsafe_rewrite_char;
pub use plan::{edit_plan, sanitize_typed};

/// Replace previously typed text with `next`, keeping the shared prefix.
pub fn replace_typed(previous: &str, next: &str) -> Result<()> {
    let previous = sanitize_typed(previous);
    let next = sanitize_typed(next);
    if previous == next {
        return Ok(());
    }
    refuse_typed_len(&next)?;
    refuse_single_line(&next)?;
    let (backspaces, suffix) = edit_plan(&previous, &next);
    if backspaces > 0 {
        let removed: String = previous
            .chars()
            .skip(previous.chars().count().saturating_sub(backspaces))
            .collect();
        if removed.chars().any(unsafe_rewrite_char) {
            bail!("无法安全修订这段字符，已保留现有文字");
        }
        refuse_if_modifiers_held()?;
        refuse_unsafe_target()?;
        platform::backspace(backspaces)?;
    }
    if !suffix.is_empty() {
        refuse_if_modifiers_held()?;
        refuse_unsafe_target()?;
        platform::type_text(&suffix)?;
    }
    Ok(())
}

mod focus;
#[cfg(test)]
pub(crate) use focus::target_matches;
pub use focus::*;

/// Whether this process runs with administrator rights.
pub fn is_elevated() -> bool {
    platform::is_elevated()
}

/// Whether the foreground window belongs to an elevated process while this
/// one is not. Windows silently drops injected input in that case (UIPI), so
/// callers should surface a hint instead of pretending to type.
pub fn foreground_blocks_typing() -> bool {
    platform::foreground_blocks_typing()
}

/// Relaunch this executable through the UAC prompt (ShellExecute "runas").
pub fn restart_elevated() -> Result<()> {
    platform::restart_elevated()
}

#[cfg(not(windows))]
mod stub;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use stub as platform;
#[cfg(windows)]
use windows as platform;

#[cfg(test)]
mod tests;
