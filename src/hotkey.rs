use anyhow::{bail, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldEvent {
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeySpec {
    pub code: u32,
    name: &'static str,
}

impl KeySpec {
    pub fn label(&self) -> &'static str {
        self.name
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
                        name: leak_name(format!("F{index}")),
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
            return Ok(Self { code, name });
        }

        if raw.chars().count() == 1 {
            let ch = raw.chars().next().unwrap_or(' ');
            if ch.is_ascii_alphabetic() {
                return Ok(Self {
                    code: ch.to_ascii_uppercase() as u32,
                    name: leak_name(ch.to_ascii_uppercase().to_string()),
                });
            }
            if ch.is_ascii_digit() {
                return Ok(Self {
                    code: ch as u32,
                    name: leak_name(ch.to_string()),
                });
            }
        }

        bail!("unknown key {raw}; use F1-F24, Ctrl, Alt, Shift, Space, CapsLock or a letter")
    }
}

fn leak_name(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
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
            return Some(Self { code, name });
        }
        if (0x70..=0x87).contains(&code) {
            return Some(Self {
                code,
                name: leak_name(format!("F{}", code - 0x70 + 1)),
            });
        }
        if (b'A' as u32..=b'Z' as u32).contains(&code) {
            return Some(Self {
                code,
                name: leak_name(((code as u8) as char).to_string()),
            });
        }
        if (b'0' as u32..=b'9' as u32).contains(&code) {
            return Some(Self {
                code,
                name: leak_name(((code as u8) as char).to_string()),
            });
        }
        None
    }
}

impl Default for KeySpec {
    fn default() -> Self {
        Self {
            code: 0x77,
            name: "F8",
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
                        if let Some(slot) = HANDLER.get() {
                            if let Ok(mut guard) = slot.lock() {
                                if let Some(callback) = guard.as_mut() {
                                    if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
                                        if !PRESSED.swap(true, Ordering::Relaxed) {
                                            callback(HoldEvent::Down);
                                        }
                                    } else if (message == WM_KEYUP || message == WM_SYSKEYUP)
                                        && PRESSED.swap(false, Ordering::Relaxed)
                                    {
                                        callback(HoldEvent::Up);
                                    }
                                }
                            }
                        }
                    }
                }
                CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
            }

            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0);
            if hook.is_null() {
                let _ = ready_tx.send(Err("cannot install the keyboard hook".to_string()));
                return;
            }
            let _ = ready_tx.send(Ok(GetCurrentThreadId()));

            let mut message: MSG = std::mem::zeroed();
            while !stop_flag.load(Ordering::Relaxed) {
                let result = GetMessageW(&mut message, std::ptr::null_mut(), 0, 0);
                if result <= 0 || message.message == WM_QUIT {
                    break;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            UnhookWindowsHookEx(hook);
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
    use std::sync::mpsc;
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, PeekMessageW, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, PM_REMOVE, WH_KEYBOARD_LL, WM_KEYDOWN,
        WM_SYSKEYDOWN,
    };

    static CAPTURE: OnceLock<Mutex<Option<mpsc::Sender<u32>>>> = OnceLock::new();
    let slot = CAPTURE.get_or_init(|| Mutex::new(None));
    let (sender, receiver) = mpsc::channel();
    {
        let mut guard = slot
            .lock()
            .map_err(|_| anyhow::anyhow!("key capture busy"))?;
        *guard = Some(sender);
    }

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let info = &*(lparam as *const KBDLLHOOKSTRUCT);
            let message = wparam as u32;
            if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
                if let Some(slot) = CAPTURE.get() {
                    if let Ok(guard) = slot.lock() {
                        if let Some(sender) = guard.as_ref() {
                            let _ = sender.send(info.vkCode);
                        }
                    }
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    let installed =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0) };
    if installed.is_null() {
        if let Ok(mut guard) = slot.lock() {
            *guard = None;
        }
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
        match receiver.recv_timeout(std::time::Duration::from_millis(30)) {
            Ok(code) => {
                captured = Some(code);
                break;
            }
            Err(_) => continue,
        }
    }

    unsafe { UnhookWindowsHookEx(installed) };
    if let Ok(mut guard) = slot.lock() {
        *guard = None;
    }

    let code = captured.ok_or_else(|| anyhow::anyhow!("10 秒内没有捕获到按键"))?;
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
