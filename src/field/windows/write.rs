use anyhow::{bail, Result};
use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Controls::{EM_REPLACESEL, EM_SETSEL};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
};

use super::{ime_composing, is_native_edit, is_password, is_readonly, send_message};

pub fn replace_native_selection(hwnd: isize, start: usize, end: usize, text: &str) -> Result<()> {
    unsafe {
        let hwnd = hwnd as HWND;
        if hwnd.is_null() || !is_native_edit(hwnd) || is_password(hwnd) || is_readonly(hwnd) {
            bail!("当前输入框不能安全改写选区");
        }
        match ime_composing(hwnd as isize) {
            Ok(true) => bail!("输入法还在组字，已停止改写选区"),
            Ok(false) => {}
            Err(_) => bail!("无法确认输入法组合状态，已停止改写选区"),
        }
        if text.encode_utf16().count() > 4096 {
            bail!("本次改写文本过长，已停止改写选区");
        }
        SetForegroundWindow(hwnd);
        if send_message(hwnd, EM_SETSEL, start, end as isize).is_none() {
            bail!("无法选中要改写的文字");
        }
        let mut wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        if send_message(hwnd, EM_REPLACESEL, 1, wide.as_mut_ptr() as isize).is_none() {
            bail!("选区改写没有送达");
        }
    }
    Ok(())
}

pub fn focus_window(hwnd: isize) -> bool {
    unsafe { SetForegroundWindow(hwnd as HWND) != 0 }
}

pub fn write_block(hwnd: isize) -> Option<&'static str> {
    unsafe {
        let hwnd = hwnd as HWND;
        if hwnd.is_null() || !is_native_edit(hwnd) {
            return None;
        }
        if is_password(hwnd) {
            Some("密码框不会上屏")
        } else if is_readonly(hwnd) {
            Some("只读框不会上屏")
        } else {
            None
        }
    }
}

pub fn is_native_control(hwnd: isize) -> bool {
    unsafe {
        let hwnd = hwnd as HWND;
        !hwnd.is_null() && is_native_edit(hwnd)
    }
}

pub fn foreground_process_name() -> Option<String> {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(foreground, &mut pid);
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 || len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}
