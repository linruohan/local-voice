mod clipboard;
pub use clipboard::copy_selection;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_REPLACESEL, EM_SETSEL};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW, GetWindowThreadProcessId,
    IsWindow, SendMessageTimeoutW, GUITHREADINFO, GWL_STYLE, SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT,
    WM_GETTEXT, WM_GETTEXTLENGTH,
};

const ES_MULTILINE: i32 = 0x0004;
const ES_PASSWORD: i32 = 0x0020;
const ES_READONLY: i32 = 0x0800;
const SEND_TIMEOUT_MS: u32 = 75;
const READ_RETRY: std::time::Duration = std::time::Duration::from_millis(300);
const READ_STEP: std::time::Duration = std::time::Duration::from_millis(30);

unsafe fn send_message(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
    let deadline = std::time::Instant::now() + READ_RETRY;
    loop {
        let mut result = 0usize;
        let ok = SendMessageTimeoutW(
            hwnd,
            msg,
            wparam,
            lparam,
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            SEND_TIMEOUT_MS,
            &mut result,
        );
        if ok != 0 {
            return Some(result as isize);
        }
        if std::time::Instant::now() >= deadline {
            note_timeout(hwnd, msg);
            return None;
        }
        std::thread::sleep(READ_STEP);
    }
}

pub(super) unsafe fn focused_hwnd() -> Option<HWND> {
    let foreground = GetForegroundWindow();
    if foreground.is_null() {
        return None;
    }
    let thread = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
    let mut info: GUITHREADINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    if GetGUIThreadInfo(thread, &mut info) != 0 && !info.hwndFocus.is_null() {
        Some(info.hwndFocus)
    } else {
        Some(foreground)
    }
}

unsafe fn is_password(hwnd: HWND) -> bool {
    GetWindowLongW(hwnd, GWL_STYLE) & ES_PASSWORD != 0
}

unsafe fn is_readonly(hwnd: HWND) -> bool {
    GetWindowLongW(hwnd, GWL_STYLE) & ES_READONLY != 0
}

unsafe fn is_native_edit(hwnd: HWND) -> bool {
    let mut class = [0u16; 64];
    let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
    if len <= 0 {
        return false;
    }
    let name = String::from_utf16_lossy(&class[..len as usize]).to_ascii_lowercase();
    name == "edit" || name.contains("richedit")
}

unsafe fn window_text(hwnd: HWND) -> Option<String> {
    let len = send_message(hwnd, WM_GETTEXTLENGTH, 0, 0)?;
    if len < 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize + 1];
    let copied = send_message(hwnd, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize)?;
    if copied < 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..copied as usize]))
}

fn note_timeout(hwnd: HWND, msg: u32) {
    let op = match msg {
        WM_GETTEXTLENGTH => "WM_GETTEXTLENGTH",
        WM_GETTEXT => "WM_GETTEXT",
        EM_GETSEL => "EM_GETSEL",
        EM_SETSEL => "EM_SETSEL",
        EM_REPLACESEL => "EM_REPLACESEL",
        _ => "SendMessageTimeout",
    };
    let alive = unsafe { IsWindow(hwnd) != 0 };
    let thread_alive = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) != 0 };
    let line = format!(
        "win32 message timeout: op={op} window_alive={alive} target_thread_alive={thread_alive}"
    );
    *TIMEOUT_DIAG
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(line);
}

pub(super) static TIMEOUT_DIAG: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

mod read;
mod write;
pub use read::*;
pub use write::*;
