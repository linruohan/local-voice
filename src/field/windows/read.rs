use crate::field::FieldSnapshot;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, OpenInputDesktop, DESKTOP_READOBJECTS,
};
use windows_sys::Win32::UI::Controls::EM_GETSEL;
use windows_sys::Win32::UI::Input::Ime::{
    ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, GCS_COMPSTR, GCS_RESULTSTR,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, GetWindowThreadProcessId, GWL_STYLE,
};

use super::{
    focused_hwnd, is_native_edit, is_password, send_message, window_text, ES_MULTILINE,
    TIMEOUT_DIAG,
};

pub fn focused_control() -> Option<isize> {
    unsafe { focused_hwnd().map(|hwnd| hwnd as isize) }
}

pub fn snapshot_focus() -> Option<FieldSnapshot> {
    unsafe { snapshot_hwnd_raw(focused_hwnd()?) }
}

pub fn snapshot_hwnd(hwnd: isize) -> Option<FieldSnapshot> {
    unsafe { snapshot_hwnd_raw(hwnd as HWND) }
}

unsafe fn snapshot_hwnd_raw(hwnd: HWND) -> Option<FieldSnapshot> {
    if hwnd.is_null() || is_password(hwnd) {
        return None;
    }
    let native = is_native_edit(hwnd);
    if !native {
        return Some(FieldSnapshot {
            hwnd: hwnd as isize,
            text: String::new(),
            sel_start: 0,
            sel_end: 0,
            native: false,
        });
    }
    let text = window_text(hwnd)?;
    let mut start = 0u32;
    let mut end = 0u32;
    send_message(
        hwnd,
        EM_GETSEL,
        &mut start as *mut u32 as usize,
        &mut end as *mut u32 as isize,
    )?;
    Some(FieldSnapshot {
        hwnd: hwnd as isize,
        text,
        sel_start: start as usize,
        sel_end: end as usize,
        native: true,
    })
}

pub fn window_process_id(hwnd: isize) -> u32 {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd as HWND, &mut pid);
        pid
    }
}

pub fn take_timeout_diag() -> Option<String> {
    TIMEOUT_DIAG
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
}

pub fn input_desktop_available() -> bool {
    unsafe {
        let desk = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desk.is_null() {
            return false;
        }
        CloseDesktop(desk);
        true
    }
}

pub fn text_still_contains(hwnd: isize, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    unsafe {
        let hwnd = hwnd as HWND;
        if hwnd.is_null() || !is_native_edit(hwnd) {
            return false;
        }
        window_text(hwnd)
            .map(|text| text.contains(needle))
            .unwrap_or(false)
    }
}

pub fn native_text(hwnd: isize) -> Option<String> {
    unsafe {
        let hwnd = hwnd as HWND;
        if hwnd.is_null() || !is_native_edit(hwnd) || is_password(hwnd) {
            return None;
        }
        window_text(hwnd)
    }
}

pub fn is_single_line(hwnd: isize) -> bool {
    unsafe {
        let hwnd = hwnd as HWND;
        !hwnd.is_null()
            && is_native_edit(hwnd)
            && GetWindowLongW(hwnd, GWL_STYLE) & ES_MULTILINE == 0
    }
}

pub fn ime_composing(hwnd: isize) -> anyhow::Result<bool> {
    if hwnd == 0 {
        return Ok(false);
    }
    unsafe {
        let context = ImmGetContext(hwnd as _);
        if context.is_null() {
            return Ok(false);
        }
        let composition = ImmGetCompositionStringW(context, GCS_COMPSTR, std::ptr::null_mut(), 0);
        let result = ImmGetCompositionStringW(context, GCS_RESULTSTR, std::ptr::null_mut(), 0);
        let released = ImmReleaseContext(hwnd as _, context);
        if composition < -1 || result < -1 || released == 0 {
            anyhow::bail!("无法确认输入法组合状态，已停止上屏");
        }
        Ok(composition > 0 || result > 0)
    }
}
