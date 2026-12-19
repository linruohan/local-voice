use anyhow::Result;

pub fn type_text(text: &str) -> Result<usize> {
    if text.is_empty() {
        return Ok(0);
    }
    platform::type_text(text)
}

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

#[cfg(windows)]
mod platform {
    use anyhow::{bail, Result};
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
        VK_RETURN,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, SW_SHOWNORMAL,
    };

    fn token_elevated(process: windows_sys::Win32::Foundation::HANDLE) -> bool {
        unsafe {
            let mut token = std::ptr::null_mut();
            if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut elevation: TOKEN_ELEVATION = std::mem::zeroed();
            let mut length = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                &mut elevation as *mut TOKEN_ELEVATION as *mut core::ffi::c_void,
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut length,
            );
            CloseHandle(token);
            ok != 0 && elevation.TokenIsElevated != 0
        }
    }

    pub fn is_elevated() -> bool {
        unsafe { token_elevated(GetCurrentProcess()) }
    }

    pub fn foreground_blocks_typing() -> bool {
        if is_elevated() {
            return false;
        }
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return false;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return false;
            }
            let elevated = token_elevated(process);
            CloseHandle(process);
            elevated
        }
    }

    pub fn restart_elevated() -> Result<()> {
        let exe = std::env::current_exe()?;
        let exe_wide: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(exe.as_os_str())
            .chain(std::iter::once(0))
            .collect();
        let verb: Vec<u16> = "runas\0".encode_utf16().collect();
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                exe_wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if result as usize <= 32 {
            bail!("无法以管理员身份重新启动（UAC 被取消？）");
        }
        Ok(())
    }

    fn key_event(vk: u16, scan: u16, flags: u32) -> INPUT {
        let mut input: INPUT = unsafe { std::mem::zeroed() };
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous = INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        };
        input
    }

    pub fn type_text(text: &str) -> Result<usize> {
        let mut events: Vec<INPUT> = Vec::with_capacity(text.len() * 2 + 4);

        for unit in text.encode_utf16() {
            match unit {
                0x0A => {
                    events.push(key_event(VK_RETURN, 0, 0));
                    events.push(key_event(VK_RETURN, 0, KEYEVENTF_KEYUP));
                }
                0x0D => {}
                other => {
                    events.push(key_event(0, other, KEYEVENTF_UNICODE));
                    events.push(key_event(0, other, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                }
            }
        }

        if events.is_empty() {
            return Ok(0);
        }

        let mut sent_total = 0usize;
        for batch in events.chunks(64) {
            let sent = unsafe {
                SendInput(
                    batch.len() as u32,
                    batch.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                )
            };
            if sent == 0 {
                bail!("SendInput was blocked (the focused window may need higher privileges)");
            }
            sent_total += sent as usize;
            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        Ok(sent_total / 2)
    }
}

#[cfg(not(windows))]
mod platform {
    use anyhow::{bail, Result};

    pub fn type_text(_text: &str) -> Result<usize> {
        bail!("typing at the cursor needs Windows in this build")
    }

    pub fn is_elevated() -> bool {
        false
    }

    pub fn foreground_blocks_typing() -> bool {
        false
    }

    pub fn restart_elevated() -> Result<()> {
        bail!("restart as administrator needs Windows in this build")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_is_a_no_op() {
        assert_eq!(type_text("").unwrap_or(0), 0);
    }
}
