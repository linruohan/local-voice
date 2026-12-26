use anyhow::{bail, Result};

use super::{focused_control, MAX_TYPED_UTF16};

#[cfg(not(windows))]
use super::stub as platform;
#[cfg(windows)]
use super::windows as platform;

/// Shift, Ctrl, Alt or Win currently down. Injected typing would become a shortcut.
pub fn modifiers_held() -> bool {
    platform::modifiers_held()
}

pub(super) fn refuse_if_modifiers_held() -> Result<()> {
    if modifiers_held() {
        bail!("检测到组合键，已停止上屏");
    }
    Ok(())
}

pub(super) fn refuse_unsafe_target() -> Result<()> {
    let control = focused_control();
    if let Some(reason) = crate::field::write_block(control) {
        bail!("{reason}");
    }
    match crate::field::ime_composing(control) {
        Ok(true) => bail!("输入法还在组字，已停止上屏"),
        Ok(false) => Ok(()),
        Err(_) => bail!("无法确认输入法组合状态，已停止上屏"),
    }
}

/// True when the focused control still has an IME composition or result string.
pub fn ime_composing(hwnd: isize) -> Result<bool> {
    crate::field::ime_composing(hwnd)
}

pub(super) fn refuse_typed_len(text: &str) -> Result<()> {
    if text.encode_utf16().count() > MAX_TYPED_UTF16 {
        bail!("本次识别文本过长，已停止上屏");
    }
    Ok(())
}

pub(super) fn refuse_single_line(text: &str) -> Result<()> {
    if text.contains('\n') && crate::field::is_single_line(focused_control()) {
        bail!("当前输入框只接受单行文字");
    }
    Ok(())
}
