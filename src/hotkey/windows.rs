use anyhow::{bail, Result};

use super::{
    HoldEvent, KeySpec, WM_CORRECT, WM_CORRECT_LAST, WM_HOLD_DOWN, WM_HOLD_UP, WM_REDO_DOWN,
    WM_REDO_UP, WM_SNIPPET_DOWN, WM_SNIPPET_UP, WM_WORD_FORGET, WM_WORD_REMEMBER, WM_WORD_TEMP,
};

#[cfg(windows)]
pub(super) type Callback = Box<dyn FnMut(HoldEvent) + Send>;

#[cfg(windows)]
pub(super) static HANDLER: std::sync::OnceLock<std::sync::Mutex<Option<Callback>>> =
    std::sync::OnceLock::new();
#[cfg(windows)]
pub(super) static TARGET_KEY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
pub(super) static CORRECT_KEY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
pub(super) static SNIPPET_KEY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
pub(super) static SNIPPET_PRESSED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
pub(super) static REDOING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
pub(super) static PRESSED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
pub(super) static HOOK_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
pub(super) static USER_ACTIVITY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
pub(super) static WORD_SHORTCUTS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
pub(super) static WORD_PRESSED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
pub(super) static CORRECTION_SHORTCUT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
pub(super) static CORRECT_LAST_PRESSED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
pub(super) const LLKHF_INJECTED: u32 = 0x10;
#[cfg(windows)]
pub(super) const LLMHF_INJECTED: u32 = 0x01;

#[cfg(windows)]
#[repr(C)]
pub(super) struct MouseLlHook {
    pub(super) pt_x: i32,
    pub(super) pt_y: i32,
    pub(super) mouse_data: u32,
    pub(super) flags: u32,
    pub(super) time: u32,
    pub(super) extra: usize,
}

#[cfg(windows)]
pub(super) fn shift_down() -> bool {
    unsafe {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(
            windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT as i32,
        ) < 0
    }
}

#[cfg(windows)]
pub(super) fn ctrl_alt_down() -> bool {
    unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_MENU,
        };
        GetAsyncKeyState(VK_CONTROL as i32) < 0 && GetAsyncKeyState(VK_MENU as i32) < 0
    }
}

#[cfg(windows)]
pub(super) fn hold_event(message: u32) -> Option<HoldEvent> {
    match message {
        WM_HOLD_DOWN => Some(HoldEvent::Down),
        WM_HOLD_UP => Some(HoldEvent::Up),
        WM_REDO_DOWN => Some(HoldEvent::RedoDown),
        WM_REDO_UP => Some(HoldEvent::RedoUp),
        WM_CORRECT => Some(HoldEvent::Correct),
        WM_SNIPPET_DOWN => Some(HoldEvent::SnippetDown),
        WM_SNIPPET_UP => Some(HoldEvent::SnippetUp),
        WM_WORD_REMEMBER => Some(HoldEvent::RememberWord),
        WM_WORD_TEMP => Some(HoldEvent::TempWord),
        WM_WORD_FORGET => Some(HoldEvent::ForgetWord),
        WM_CORRECT_LAST => Some(HoldEvent::CorrectLast),
        _ => None,
    }
}

#[cfg(windows)]
pub(super) fn mouse_button(
    message: u32,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> Option<(u32, bool)> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_XBUTTONDOWN, WM_XBUTTONUP};
    let down = message == WM_XBUTTONDOWN;
    if !down && message != WM_XBUTTONUP {
        return None;
    }
    let info = unsafe { &*(lparam as *const MouseLlHook) };
    let which = (info.mouse_data >> 16) as u16;
    let code = match which {
        1 => 0x05,
        2 => 0x06,
        _ => return None,
    };
    Some((code, down))
}

#[cfg(windows)]
pub(super) fn capture_key(timeout: std::time::Duration) -> Result<KeySpec> {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, PeekMessageW, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, PM_REMOVE, WH_KEYBOARD_LL, WH_MOUSE_LL,
        WM_KEYDOWN, WM_SYSKEYDOWN,
    };

    static CAPTURE_BUSY: AtomicBool = AtomicBool::new(false);
    static CAPTURE_ARMED: AtomicBool = AtomicBool::new(false);
    static CAPTURED_KEY: AtomicU32 = AtomicU32::new(0);

    struct CaptureGuard;
    impl Drop for CaptureGuard {
        fn drop(&mut self) {
            CAPTURE_ARMED.store(false, Ordering::Relaxed);
            CAPTURED_KEY.store(0, Ordering::Relaxed);
            CAPTURE_BUSY.store(false, Ordering::Relaxed);
        }
    }

    if CAPTURE_BUSY.swap(true, Ordering::SeqCst) {
        bail!("key capture busy");
    }
    let _guard = CaptureGuard;
    CAPTURED_KEY.store(0, Ordering::Relaxed);
    CAPTURE_ARMED.store(true, Ordering::Relaxed);

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let info = &*(lparam as *const KBDLLHOOKSTRUCT);
            let message = wparam as u32;
            if (message == WM_KEYDOWN || message == WM_SYSKEYDOWN)
                && CAPTURE_ARMED.load(Ordering::Relaxed)
            {
                let _ = CAPTURED_KEY.compare_exchange(
                    0,
                    info.vkCode,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                );
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    unsafe extern "system" fn mouse_capture(
        code: i32,
        wparam: windows_sys::Win32::Foundation::WPARAM,
        lparam: windows_sys::Win32::Foundation::LPARAM,
    ) -> windows_sys::Win32::Foundation::LRESULT {
        if code >= 0 && CAPTURE_ARMED.load(Ordering::Relaxed) {
            if let Some((button, true)) = mouse_button(wparam as u32, lparam) {
                let _ =
                    CAPTURED_KEY.compare_exchange(0, button, Ordering::Relaxed, Ordering::Relaxed);
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    let installed =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0) };
    if installed.is_null() {
        bail!("cannot install the keyboard hook");
    }
    let mouse_installed =
        unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_capture), std::ptr::null_mut(), 0) };

    let deadline = std::time::Instant::now() + timeout;
    let mut captured = None;
    let mut message: MSG = unsafe { std::mem::zeroed() };

    while std::time::Instant::now() < deadline {
        while unsafe { PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let code = CAPTURED_KEY.load(Ordering::Relaxed);
        if code != 0 {
            captured = Some(code);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }

    unsafe { UnhookWindowsHookEx(installed) };
    if !mouse_installed.is_null() {
        unsafe { UnhookWindowsHookEx(mouse_installed) };
    }

    let code = captured
        .ok_or_else(|| anyhow::anyhow!("{} 秒内没有捕获到按键", timeout.as_secs().max(1)))?;
    KeySpec::from_code(code).ok_or_else(|| {
        anyhow::anyhow!("这个按键不支持，改用 F1-F24、字母数字、Ctrl/Alt/Shift 或鼠标侧键")
    })
}
