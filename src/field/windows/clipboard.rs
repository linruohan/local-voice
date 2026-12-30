use super::focused_hwnd;
use anyhow::{bail, Result};
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardOwner, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

pub fn copy_selection(target: isize) -> Option<String> {
    if crate::insert::modifiers_held() {
        return None;
    }
    if target != 0 && unsafe { focused_hwnd() }.map(|hwnd| hwnd as isize) != Some(target) {
        return None;
    }
    let snapshot = snapshot_clipboard()?;
    let sequence = unsafe { GetClipboardSequenceNumber() };
    if !send_copy() {
        return None;
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(550);
    let mut copied: Option<String> = None;
    while std::time::Instant::now() < deadline {
        if unsafe { GetClipboardSequenceNumber() } != sequence {
            if target != 0 && !clipboard_owner_matches(target) {
                let _ = restore_clipboard(&snapshot);
                return None;
            }
            if target != 0 && unsafe { focused_hwnd() }.map(|hwnd| hwnd as isize) != Some(target) {
                let _ = restore_clipboard(&snapshot);
                return None;
            }
            copied = clipboard_text().map(|text| text.chars().take(1024).collect());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if unsafe { GetClipboardSequenceNumber() } != sequence {
        let _ = restore_clipboard(&snapshot);
    }
    copied.filter(|text| !text.trim().is_empty())
}

fn clipboard_owner_matches(target: isize) -> bool {
    unsafe {
        let owner = GetClipboardOwner();
        if owner.is_null() {
            return false;
        }
        let mut owner_pid = 0u32;
        let mut target_pid = 0u32;
        GetWindowThreadProcessId(owner, &mut owner_pid);
        GetWindowThreadProcessId(target as HWND, &mut target_pid);
        owner_pid != 0 && owner_pid == target_pid
    }
}

struct ClipBlob {
    format: u32,
    bytes: Vec<u8>,
}

fn snapshot_clipboard() -> Option<Vec<ClipBlob>> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut blobs = Vec::new();
        let mut format = 0u32;
        let mut ok = true;
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                break;
            }
            if is_complex_format(format) {
                ok = false;
                break;
            }
            if !is_restorable_format(format) {
                ok = false;
                break;
            }
            if let Some(bytes) = clipboard_bytes(format) {
                blobs.push(ClipBlob { format, bytes });
            }
        }
        CloseClipboard();
        if ok {
            Some(blobs)
        } else {
            None
        }
    }
}

fn restore_clipboard(blobs: &[ClipBlob]) -> Result<()> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            bail!("无法打开剪贴板");
        }
        EmptyClipboard();
        for blob in blobs {
            let handle = GlobalAlloc(GMEM_MOVEABLE, blob.bytes.len().max(1));
            if handle.is_null() {
                continue;
            }
            let ptr = GlobalLock(handle) as *mut u8;
            if ptr.is_null() {
                GlobalFree(handle);
                continue;
            }
            if !blob.bytes.is_empty() {
                std::ptr::copy_nonoverlapping(blob.bytes.as_ptr(), ptr, blob.bytes.len());
            }
            GlobalUnlock(handle);
            // The clipboard owns the handle once SetClipboardData succeeds.
            if SetClipboardData(blob.format, handle as HANDLE).is_null() {
                GlobalFree(handle);
            }
        }
        CloseClipboard();
    }
    Ok(())
}

unsafe fn clipboard_bytes(format: u32) -> Option<Vec<u8>> {
    let handle = GetClipboardData(format);
    if handle.is_null() {
        return None;
    }
    let size = GlobalSize(handle as _);
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let ptr = GlobalLock(handle as _) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
    GlobalUnlock(handle as _);
    Some(bytes)
}

fn is_complex_format(format: u32) -> bool {
    matches!(format, 2 | 3 | 6 | 8 | 9 | 11 | 12 | 14 | 15 | 17)
}

fn is_restorable_format(format: u32) -> bool {
    if matches!(format, 1 | 7 | 13 | 16) {
        return true;
    }
    let Some(name) = clipboard_format_name(format) else {
        return false;
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "html format"
            | "rich text format"
            | "text/html"
            | "chromium internal source url"
            | "uniformresourcelocator"
            | "uniformresourcelocatorw"
    )
}

fn clipboard_format_name(format: u32) -> Option<String> {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClipboardFormatNameW(format, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        None
    } else {
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT as u32);
        let text = if handle.is_null() {
            None
        } else {
            let ptr = GlobalLock(handle as _) as *const u16;
            if ptr.is_null() {
                None
            } else {
                // Bound the NUL scan by the allocation size: some apps put
                // data on the clipboard without a terminator.
                let limit = GlobalSize(handle as _) / std::mem::size_of::<u16>();
                let mut len = 0usize;
                while len < limit && *ptr.add(len) != 0 {
                    len += 1;
                }
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                GlobalUnlock(handle as _);
                Some(text)
            }
        };
        CloseClipboard();
        text
    }
}

fn send_copy() -> bool {
    if crate::insert::modifiers_held() {
        return false;
    }
    fn key(vk: u16, up: bool) -> INPUT {
        let mut input: INPUT = unsafe { std::mem::zeroed() };
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous = INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        };
        input
    }
    let events = [
        key(VK_CONTROL, false),
        key(b'C' as u16, false),
        key(b'C' as u16, true),
        key(VK_CONTROL, true),
    ];
    unsafe {
        SendInput(
            events.len() as u32,
            events.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        ) == events.len() as u32
    }
}
