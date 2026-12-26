use anyhow::{bail, Result};

use super::{HoldEvent, KeySpec};

#[cfg(windows)]
use super::{
    WM_CORRECT, WM_CORRECT_LAST, WM_HOLD_DOWN, WM_HOLD_UP, WM_REDO_DOWN, WM_REDO_UP,
    WM_SNIPPET_DOWN, WM_SNIPPET_UP, WM_WORD_FORGET, WM_WORD_REMEMBER, WM_WORD_TEMP,
};

#[cfg(windows)]
use super::windows::{
    ctrl_alt_down, hold_event, mouse_button, shift_down, MouseLlHook, CORRECTION_SHORTCUT,
    CORRECT_KEY, CORRECT_LAST_PRESSED, HANDLER, HOOK_THREAD, LLKHF_INJECTED, LLMHF_INJECTED,
    PRESSED, REDOING, SNIPPET_KEY, SNIPPET_PRESSED, TARGET_KEY, USER_ACTIVITY, WORD_PRESSED,
    WORD_SHORTCUTS,
};

pub struct HoldListener {
    #[cfg(windows)]
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg(windows)]
    thread_id: u32,
    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,
}

impl HoldListener {
    #[cfg(windows)]
    pub fn start<F>(key: KeySpec, handler: F) -> Result<Self>
    where
        F: FnMut(HoldEvent) + Send + 'static,
    {
        Self::start_watch(key, None, None, handler)
    }

    #[cfg(windows)]
    pub fn start_watch<F>(
        key: KeySpec,
        correct: Option<KeySpec>,
        snippet: Option<KeySpec>,
        handler: F,
    ) -> Result<Self>
    where
        F: FnMut(HoldEvent) + Send + 'static,
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};

        let slot = HANDLER.get_or_init(|| Mutex::new(None));
        {
            let mut guard = slot.lock().map_err(|_| anyhow::anyhow!("hook busy"))?;
            *guard = Some(Box::new(handler));
        }
        TARGET_KEY.store(key.code, Ordering::Relaxed);
        CORRECT_KEY.store(
            correct.map(|spec| spec.code).unwrap_or(0),
            Ordering::Relaxed,
        );
        SNIPPET_KEY.store(
            snippet.map(|spec| spec.code).unwrap_or(0),
            Ordering::Relaxed,
        );
        PRESSED.store(false, Ordering::Relaxed);
        SNIPPET_PRESSED.store(false, Ordering::Relaxed);
        REDOING.store(false, Ordering::Relaxed);

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<std::result::Result<u32, String>>();

        let thread = std::thread::spawn(move || unsafe {
            use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
            use windows_sys::Win32::System::Threading::GetCurrentThreadId;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
                UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
                WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
            };

            unsafe extern "system" fn hook_proc(
                code: i32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> LRESULT {
                if code >= 0 {
                    let info = &*(lparam as *const KBDLLHOOKSTRUCT);
                    let message = wparam as u32;
                    let vk = info.vkCode;
                    let thread_id = HOOK_THREAD.load(Ordering::Relaxed);
                    if WORD_SHORTCUTS.load(Ordering::Relaxed)
                        && matches!(vk, 0x74..=0x76)
                        && ctrl_alt_down()
                    {
                        if thread_id != 0 {
                            if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
                                if WORD_PRESSED.swap(vk, Ordering::Relaxed) != vk {
                                    let word_message = match vk {
                                        0x74 => WM_WORD_FORGET,
                                        0x75 => WM_WORD_TEMP,
                                        _ => WM_WORD_REMEMBER,
                                    };
                                    let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                        thread_id,
                                        word_message,
                                        0,
                                        0,
                                    );
                                }
                            } else if (message == WM_KEYUP || message == WM_SYSKEYUP)
                                && WORD_PRESSED.load(Ordering::Relaxed) == vk
                            {
                                WORD_PRESSED.store(0, Ordering::Relaxed);
                            }
                        }
                        return 1;
                    }
                    if CORRECTION_SHORTCUT.load(Ordering::Relaxed) && vk == 0x77 && ctrl_alt_down()
                    {
                        if thread_id != 0 {
                            if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
                                if !CORRECT_LAST_PRESSED.swap(true, Ordering::Relaxed) {
                                    let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                        thread_id,
                                        WM_CORRECT_LAST,
                                        0,
                                        0,
                                    );
                                }
                            } else if (message == WM_KEYUP || message == WM_SYSKEYUP)
                                && CORRECT_LAST_PRESSED.swap(false, Ordering::Relaxed)
                            {
                            }
                        }
                        return 1;
                    }
                    if vk == TARGET_KEY.load(Ordering::Relaxed) {
                        if thread_id != 0 {
                            if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
                                if !PRESSED.swap(true, Ordering::Relaxed) {
                                    let redo = shift_down();
                                    REDOING.store(redo, Ordering::Relaxed);
                                    let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                        thread_id,
                                        if redo { WM_REDO_DOWN } else { WM_HOLD_DOWN },
                                        0,
                                        0,
                                    );
                                }
                            } else if (message == WM_KEYUP || message == WM_SYSKEYUP)
                                && PRESSED.swap(false, Ordering::Relaxed)
                            {
                                let redo = REDOING.swap(false, Ordering::Relaxed);
                                let _ =
                                    windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                        thread_id,
                                        if redo { WM_REDO_UP } else { WM_HOLD_UP },
                                        0,
                                        0,
                                    );
                            }
                        }
                        // Keep the hold key from typing into the focused app.
                        return 1;
                    }
                    if vk != 0 && vk == CORRECT_KEY.load(Ordering::Relaxed) {
                        if thread_id != 0 && (message == WM_KEYDOWN || message == WM_SYSKEYDOWN) {
                            let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                thread_id, WM_CORRECT, 0, 0,
                            );
                        }
                        return 1;
                    }
                    if vk != 0 && vk == SNIPPET_KEY.load(Ordering::Relaxed) {
                        if thread_id != 0 {
                            if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
                                if !SNIPPET_PRESSED.swap(true, Ordering::Relaxed) {
                                    let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                        thread_id, WM_SNIPPET_DOWN, 0, 0,
                                    );
                                }
                            } else if (message == WM_KEYUP || message == WM_SYSKEYUP)
                                && SNIPPET_PRESSED.swap(false, Ordering::Relaxed)
                            {
                                let _ =
                                    windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                        thread_id,
                                        WM_SNIPPET_UP,
                                        0,
                                        0,
                                    );
                            }
                        }
                        return 1;
                    }
                    let injected = info.flags & LLKHF_INJECTED != 0;
                    if !injected && (message == WM_KEYDOWN || message == WM_SYSKEYDOWN) {
                        USER_ACTIVITY.store(true, Ordering::Relaxed);
                    }
                }
                CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
            }

            unsafe extern "system" fn mouse_proc(
                code: i32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> LRESULT {
                if code >= 0 {
                    if let Some((button, down)) = mouse_button(wparam as u32, lparam) {
                        if button == TARGET_KEY.load(Ordering::Relaxed) {
                            let thread_id = HOOK_THREAD.load(Ordering::Relaxed);
                            if thread_id != 0 {
                                if down {
                                    if !PRESSED.swap(true, Ordering::Relaxed) {
                                        let redo = shift_down();
                                        REDOING.store(redo, Ordering::Relaxed);
                                        let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                            thread_id,
                                            if redo { WM_REDO_DOWN } else { WM_HOLD_DOWN },
                                            0,
                                            0,
                                        );
                                    }
                                } else if PRESSED.swap(false, Ordering::Relaxed) {
                                    let redo = REDOING.swap(false, Ordering::Relaxed);
                                    let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                        thread_id,
                                        if redo { WM_REDO_UP } else { WM_HOLD_UP },
                                        0,
                                        0,
                                    );
                                }
                            }
                            // Side buttons otherwise navigate Back/Forward.
                            return 1;
                        }
                    }
                    let info = &*(lparam as *const MouseLlHook);
                    let injected = info.flags & LLMHF_INJECTED != 0;
                    let message = wparam as u32;
                    if !injected
                        && matches!(
                            message,
                            windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN
                                | windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONDOWN
                                | windows_sys::Win32::UI::WindowsAndMessaging::WM_MBUTTONDOWN
                        )
                    {
                        USER_ACTIVITY.store(true, Ordering::Relaxed);
                    }
                }
                CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
            }

            let thread_id = GetCurrentThreadId();
            HOOK_THREAD.store(thread_id, Ordering::Relaxed);
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0);
            if hook.is_null() {
                HOOK_THREAD.store(0, Ordering::Relaxed);
                let _ = ready_tx.send(Err("cannot install the keyboard hook".to_string()));
                return;
            }
            let mouse_hook =
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), std::ptr::null_mut(), 0);
            let target = TARGET_KEY.load(Ordering::Relaxed);
            if mouse_hook.is_null() && (target == 0x05 || target == 0x06) {
                UnhookWindowsHookEx(hook);
                HOOK_THREAD.store(0, Ordering::Relaxed);
                let _ = ready_tx.send(Err("cannot install the mouse hook".to_string()));
                return;
            }
            let _ = ready_tx.send(Ok(thread_id));

            let mut message: MSG = std::mem::zeroed();
            while !stop_flag.load(Ordering::Relaxed) {
                let result = GetMessageW(&mut message, std::ptr::null_mut(), 0, 0);
                if result <= 0 || message.message == WM_QUIT {
                    break;
                }
                if let Some(event) = hold_event(message.message) {
                    if let Some(slot) = HANDLER.get() {
                        if let Ok(mut guard) = slot.lock() {
                            if let Some(callback) = guard.as_mut() {
                                callback(event);
                            }
                        }
                    }
                    continue;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            UnhookWindowsHookEx(hook);
            if !mouse_hook.is_null() {
                UnhookWindowsHookEx(mouse_hook);
            }
            HOOK_THREAD.store(0, Ordering::Relaxed);
        });

        let thread_id = match ready_rx.recv_timeout(std::time::Duration::from_secs(3)) {
            Ok(Ok(id)) => id,
            Ok(Err(message)) => bail!(message),
            Err(_) => bail!("the keyboard hook did not start"),
        };

        Ok(Self {
            stop,
            thread_id,
            thread: Some(thread),
        })
    }

    #[cfg(not(windows))]
    pub fn start<F>(_key: KeySpec, _handler: F) -> Result<Self>
    where
        F: FnMut(HoldEvent) + Send + 'static,
    {
        bail!("hold-to-talk needs Windows in this build")
    }

    #[cfg(not(windows))]
    pub fn start_watch<F>(
        _key: KeySpec,
        _correct: Option<KeySpec>,
        _snippet: Option<KeySpec>,
        _handler: F,
    ) -> Result<Self>
    where
        F: FnMut(HoldEvent) + Send + 'static,
    {
        bail!("hold-to-talk needs Windows in this build")
    }

    #[cfg(windows)]
    pub fn stop(&mut self) {
        use std::sync::atomic::Ordering;
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};

        self.stop.store(true, Ordering::Relaxed);
        if self.thread_id != 0 {
            unsafe {
                PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        if let Some(slot) = HANDLER.get() {
            if let Ok(mut guard) = slot.lock() {
                *guard = None;
            }
        }
        TARGET_KEY.store(0, Ordering::Relaxed);
        CORRECT_KEY.store(0, Ordering::Relaxed);
        SNIPPET_KEY.store(0, Ordering::Relaxed);
        WORD_PRESSED.store(0, Ordering::Relaxed);
        HOOK_THREAD.store(0, Ordering::Relaxed);
    }

    #[cfg(not(windows))]
    pub fn stop(&mut self) {}
}

impl Drop for HoldListener {
    fn drop(&mut self) {
        self.stop();
    }
}
