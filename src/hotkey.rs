use anyhow::{bail, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldEvent {
    Down,
    Up,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySpec {
    pub code: u32,
    name: String,
}

impl KeySpec {
    pub fn label(&self) -> &str {
        &self.name
    }

    pub fn parse(value: &str) -> Result<Self> {
        let raw = value.trim();
        if raw.is_empty() {
            bail!("empty key name");
        }
        let lower = raw.to_ascii_lowercase().replace(['-', '_', ' '], "");

        if let Some(number) = lower.strip_prefix('f') {
            if let Ok(index) = number.parse::<u32>() {
                if (1..=24).contains(&index) {
                    return Ok(Self {
                        code: 0x70 + index - 1,
                        name: format!("F{index}"),
                    });
                }
            }
        }

        let named: Option<(u32, &'static str)> = match lower.as_str() {
            "rightctrl" | "rctrl" => Some((0xA3, "RightCtrl")),
            "rightalt" | "ralt" | "altgr" => Some((0xA5, "RightAlt")),
            "leftctrl" | "lctrl" | "ctrl" => Some((0xA2, "LeftCtrl")),
            "leftalt" | "lalt" | "alt" => Some((0xA4, "LeftAlt")),
            "rightshift" | "rshift" => Some((0xA1, "RightShift")),
            "leftshift" | "lshift" | "shift" => Some((0xA0, "LeftShift")),
            "capslock" => Some((0x14, "CapsLock")),
            "scrolllock" => Some((0x91, "ScrollLock")),
            "pause" => Some((0x13, "Pause")),
            "space" => Some((0x20, "Space")),
            "tab" => Some((0x09, "Tab")),
            "insert" => Some((0x2D, "Insert")),
            _ => None,
        };
        if let Some((code, name)) = named {
            return Ok(Self {
                code,
                name: name.to_string(),
            });
        }

        if raw.chars().count() == 1 {
            let ch = raw.chars().next().unwrap_or(' ');
            if ch.is_ascii_alphabetic() {
                return Ok(Self {
                    code: ch.to_ascii_uppercase() as u32,
                    name: ch.to_ascii_uppercase().to_string(),
                });
            }
            if ch.is_ascii_digit() {
                return Ok(Self {
                    code: ch as u32,
                    name: ch.to_string(),
                });
            }
        }

        bail!("unknown key {raw}; use F1-F24, Ctrl, Alt, Shift, Space, CapsLock or a letter")
    }
}

impl KeySpec {
    pub fn from_code(code: u32) -> Option<Self> {
        let named: Option<&'static str> = match code {
            0xA3 => Some("RightCtrl"),
            0xA5 => Some("RightAlt"),
            0xA2 => Some("LeftCtrl"),
            0xA4 => Some("LeftAlt"),
            0xA1 => Some("RightShift"),
            0xA0 => Some("LeftShift"),
            0x14 => Some("CapsLock"),
            0x91 => Some("ScrollLock"),
            0x13 => Some("Pause"),
            0x20 => Some("Space"),
            0x09 => Some("Tab"),
            0x2D => Some("Insert"),
            _ => None,
        };
        if let Some(name) = named {
            return Some(Self {
                code,
                name: name.to_string(),
            });
        }
        if (0x70..=0x87).contains(&code) {
            return Some(Self {
                code,
                name: format!("F{}", code - 0x70 + 1),
            });
        }
        if (b'A' as u32..=b'Z' as u32).contains(&code) {
            return Some(Self {
                code,
                name: ((code as u8) as char).to_string(),
            });
        }
        if (b'0' as u32..=b'9' as u32).contains(&code) {
            return Some(Self {
                code,
                name: ((code as u8) as char).to_string(),
            });
        }
        None
    }
}

impl Default for KeySpec {
    fn default() -> Self {
        Self {
            code: 0x77,
            name: "F8".to_string(),
        }
    }
}

#[cfg(windows)]
type Callback = Box<dyn FnMut(HoldEvent) + Send>;

#[cfg(windows)]
static HANDLER: std::sync::OnceLock<std::sync::Mutex<Option<Callback>>> =
    std::sync::OnceLock::new();
#[cfg(windows)]
static TARGET_KEY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
static PRESSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
static HOOK_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
const WM_HOLD_DOWN: u32 = 0x8000 + 21;
#[cfg(windows)]
const WM_HOLD_UP: u32 = 0x8000 + 22;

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
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};

        let slot = HANDLER.get_or_init(|| Mutex::new(None));
        {
            let mut guard = slot.lock().map_err(|_| anyhow::anyhow!("hook busy"))?;
            *guard = Some(Box::new(handler));
        }
        TARGET_KEY.store(key.code, Ordering::Relaxed);
        PRESSED.store(false, Ordering::Relaxed);

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<std::result::Result<u32, String>>();

        let thread = std::thread::spawn(move || unsafe {
            use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
            use windows_sys::Win32::System::Threading::GetCurrentThreadId;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
                UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
                WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
            };

            unsafe extern "system" fn hook_proc(
                code: i32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> LRESULT {
                if code >= 0 {
                    let info = &*(lparam as *const KBDLLHOOKSTRUCT);
                    let message = wparam as u32;
                    if info.vkCode == TARGET_KEY.load(Ordering::Relaxed) {
                        let thread_id = HOOK_THREAD.load(Ordering::Relaxed);
                        if thread_id != 0 {
                            if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
                                if !PRESSED.swap(true, Ordering::Relaxed) {
                                    let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                        thread_id,
                                        WM_HOLD_DOWN,
                                        0,
                                        0,
                                    );
                                }
                            } else if (message == WM_KEYUP || message == WM_SYSKEYUP)
                                && PRESSED.swap(false, Ordering::Relaxed)
                            {
                                let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                                    thread_id,
                                    WM_HOLD_UP,
                                    0,
                                    0,
                                );
                            }
                        }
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
            let _ = ready_tx.send(Ok(thread_id));

            let mut message: MSG = std::mem::zeroed();
            while !stop_flag.load(Ordering::Relaxed) {
                let result = GetMessageW(&mut message, std::ptr::null_mut(), 0, 0);
                if result <= 0 || message.message == WM_QUIT {
                    break;
                }
                if message.message == WM_HOLD_DOWN || message.message == WM_HOLD_UP {
                    if let Some(slot) = HANDLER.get() {
                        if let Ok(mut guard) = slot.lock() {
                            if let Some(callback) = guard.as_mut() {
                                callback(if message.message == WM_HOLD_DOWN {
                                    HoldEvent::Down
                                } else {
                                    HoldEvent::Up
                                });
                            }
                        }
                    }
                    continue;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            UnhookWindowsHookEx(hook);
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

#[cfg(windows)]
pub fn capture_key(timeout: std::time::Duration) -> Result<KeySpec> {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, PeekMessageW, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, PM_REMOVE, WH_KEYBOARD_LL, WM_KEYDOWN,
        WM_SYSKEYDOWN,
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

    let installed =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0) };
    if installed.is_null() {
        bail!("cannot install the keyboard hook");
    }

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

    let code = captured.ok_or_else(|| {
        anyhow::anyhow!("{} 秒内没有捕获到按键", timeout.as_secs().max(1))
    })?;
    KeySpec::from_code(code)
        .ok_or_else(|| anyhow::anyhow!("这个按键不支持，改用 F1-F24、字母数字或 Ctrl/Alt/Shift"))
}

#[cfg(not(windows))]
pub fn capture_key(_timeout: std::time::Duration) -> Result<KeySpec> {
    bail!("key capture needs Windows in this build")
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_keys() {
        assert_eq!(KeySpec::parse("F8").unwrap().code, 0x77);
        assert_eq!(KeySpec::parse("f12").unwrap().code, 0x7B);
        assert_eq!(KeySpec::parse("RightCtrl").unwrap().code, 0xA3);
        assert_eq!(KeySpec::parse("a").unwrap().code, 'A' as u32);
        assert!(KeySpec::parse("HyperKey").is_err());
    }

    #[test]
    fn default_key_is_f8() {
        assert_eq!(KeySpec::default().label(), "F8");
    }
}
