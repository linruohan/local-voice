use anyhow::{bail, Result};
use unicode_general_category::{get_general_category, GeneralCategory};
use unicode_normalization::UnicodeNormalization;

/// Maximum UTF-16 units accepted for one injected utterance.
pub const MAX_TYPED_UTF16: usize = 4096;

pub fn type_text(text: &str) -> Result<usize> {
    let text = sanitize_typed(text);
    if text.is_empty() {
        return Ok(0);
    }
    refuse_typed_len(&text)?;
    refuse_single_line(&text)?;
    refuse_if_modifiers_held()?;
    refuse_unsafe_target()?;
    platform::type_text(&text)
}

/// Shift, Ctrl, Alt or Win currently down. Injected typing would become a shortcut.
pub fn modifiers_held() -> bool {
    platform::modifiers_held()
}

fn refuse_if_modifiers_held() -> Result<()> {
    if modifiers_held() {
        bail!("检测到组合键，已停止上屏");
    }
    Ok(())
}

fn refuse_unsafe_target() -> Result<()> {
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

fn refuse_typed_len(text: &str) -> Result<()> {
    if text.encode_utf16().count() > MAX_TYPED_UTF16 {
        bail!("本次识别文本过长，已停止上屏");
    }
    Ok(())
}

fn refuse_single_line(text: &str) -> Result<()> {
    if text.contains('\n') && crate::field::is_single_line(focused_control()) {
        bail!("当前输入框只接受单行文字");
    }
    Ok(())
}

/// Drop control characters that would otherwise become stray keys, then NFC.
pub fn sanitize_typed(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch == '\n' || ch == '\t' {
                ch
            } else if ch.is_control() || ch == '\u{2028}' || ch == '\u{2029}' {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>()
        .nfc()
        .collect()
}

/// Replace previously typed text with `next`, keeping the shared prefix.
pub fn replace_typed(previous: &str, next: &str) -> Result<()> {
    let previous = sanitize_typed(previous);
    let next = sanitize_typed(next);
    if previous == next {
        return Ok(());
    }
    refuse_typed_len(&next)?;
    refuse_single_line(&next)?;
    let (backspaces, suffix) = edit_plan(&previous, &next);
    if backspaces > 0 {
        let removed: String = previous
            .chars()
            .skip(previous.chars().count().saturating_sub(backspaces))
            .collect();
        if removed.chars().any(unsafe_rewrite_char) {
            bail!("无法安全修订这段字符，已保留现有文字");
        }
        refuse_if_modifiers_held()?;
        refuse_unsafe_target()?;
        platform::backspace(backspaces)?;
    }
    if !suffix.is_empty() {
        refuse_if_modifiers_held()?;
        refuse_unsafe_target()?;
        platform::type_text(&suffix)?;
    }
    Ok(())
}

/// Editors disagree about how many Backspaces erase these characters.
fn unsafe_rewrite_char(ch: char) -> bool {
    let code = ch as u32;
    code > 0xFFFF
        || matches!(
            get_general_category(ch),
            GeneralCategory::Control
                | GeneralCategory::Format
                | GeneralCategory::Surrogate
                | GeneralCategory::PrivateUse
                | GeneralCategory::Unassigned
                | GeneralCategory::NonspacingMark
                | GeneralCategory::SpacingMark
                | GeneralCategory::EnclosingMark
        )
        || (0x1100..=0x11FF).contains(&code)
}

/// How many trailing characters to delete, and what to type afterwards.
pub fn edit_plan(previous: &str, next: &str) -> (usize, String) {
    let old: Vec<char> = previous.chars().collect();
    let new: Vec<char> = next.chars().collect();
    let mut keep = 0usize;
    while keep < old.len() && keep < new.len() && old[keep] == new[keep] {
        keep += 1;
    }
    (old.len() - keep, new[keep..].iter().collect())
}

/// Foreground window identity, used to stop live typing after a focus change.
pub fn foreground_id() -> isize {
    platform::foreground_id()
}

/// Focused control inside the foreground window. `0` means the query failed.
pub fn focused_control() -> isize {
    platform::focused_control()
}

/// Top-level window and focused control captured together.
pub fn capture_target() -> (isize, isize) {
    (foreground_id(), focused_control())
}

/// True only when both handles were readable and still match the live focus.
/// A brief mismatch is retried for about 300 ms before typing stops.
pub fn target_still_focused(window: isize, control: isize) -> bool {
    if window == 0 || control == 0 {
        return false;
    }
    let deadline = std::time::Instant::now() + FOCUS_RETRY_DEADLINE;
    loop {
        if target_matches(window, control, foreground_id(), focused_control()) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(FOCUS_RETRY_INTERVAL);
    }
}

const FOCUS_RETRY_DEADLINE: std::time::Duration = std::time::Duration::from_millis(300);
const FOCUS_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(30);

fn target_matches(window: isize, control: isize, now_window: isize, now_control: isize) -> bool {
    window != 0
        && control != 0
        && now_window != 0
        && now_control != 0
        && now_window == window
        && now_control == control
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
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, VK_BACK, VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
        SW_SHOWNORMAL,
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

    pub fn modifiers_held() -> bool {
        unsafe {
            [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                .into_iter()
                .any(|key| GetAsyncKeyState(key as i32) as u16 & 0x8000 != 0)
        }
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
            if sent != batch.len() as u32 {
                bail!("SendInput was blocked (the focused window may need higher privileges)");
            }
            sent_total += sent as usize;
            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        Ok(sent_total / 2)
    }

    pub fn backspace(count: usize) -> Result<()> {
        if count == 0 {
            return Ok(());
        }
        let mut events: Vec<INPUT> = Vec::with_capacity(count * 2);
        for _ in 0..count {
            events.push(key_event(VK_BACK, 0, 0));
            events.push(key_event(VK_BACK, 0, KEYEVENTF_KEYUP));
        }
        for batch in events.chunks(64) {
            let sent = unsafe {
                SendInput(
                    batch.len() as u32,
                    batch.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                )
            };
            if sent != batch.len() as u32 {
                bail!("SendInput was blocked (the focused window may need higher privileges)");
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Ok(())
    }

    pub fn foreground_id() -> isize {
        unsafe { GetForegroundWindow() as isize }
    }

    pub fn focused_control() -> isize {
        unsafe {
            let foreground = GetForegroundWindow();
            if foreground.is_null() {
                return 0;
            }
            let thread = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
            let mut info: GUITHREADINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if GetGUIThreadInfo(thread, &mut info) == 0 || info.hwndFocus.is_null() {
                return 0;
            }
            info.hwndFocus as isize
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use anyhow::{bail, Result};

    pub fn modifiers_held() -> bool {
        false
    }

    pub fn type_text(_text: &str) -> Result<usize> {
        bail!("typing at the cursor needs Windows in this build")
    }

    pub fn backspace(_count: usize) -> Result<()> {
        bail!("typing at the cursor needs Windows in this build")
    }

    pub fn foreground_id() -> isize {
        0
    }

    pub fn focused_control() -> isize {
        0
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

    #[test]
    fn edit_plan_keeps_the_shared_prefix() {
        assert_eq!(edit_plan("今天", "今天天气"), (0, "天气".to_string()));
        assert_eq!(
            edit_plan("今天天气", "今天天气不错。"),
            (0, "不错。".to_string())
        );
        assert_eq!(edit_plan("三点", "3点"), (2, "3点".to_string()));
        assert_eq!(edit_plan("HTML", "HTML"), (0, String::new()));
    }

    #[test]
    fn complex_unicode_rewrites_are_refused() {
        let error = replace_typed("你好😀", "你好😃").unwrap_err();
        assert!(error.to_string().contains("无法安全修订"));
        assert!(!unsafe_rewrite_char('今'));
        assert!(unsafe_rewrite_char('😀'));
        assert!(unsafe_rewrite_char('\u{200B}'));
        assert!(unsafe_rewrite_char('\u{0301}'));
        assert_eq!(sanitize_typed("e\u{0301}"), "é");
        assert!(refuse_typed_len(&"字".repeat(MAX_TYPED_UTF16 + 1)).is_err());
        assert!(refuse_typed_len("今天开会").is_ok());
    }

    #[test]
    fn sanitize_turns_controls_into_spaces() {
        assert_eq!(sanitize_typed("你好\u{0007}世界"), "你好 世界");
        assert_eq!(sanitize_typed("一行\n二行"), "一行\n二行");
    }

    #[test]
    fn unread_or_changed_focus_stops_typing() {
        assert!(target_matches(10, 20, 10, 20));
        assert!(!target_matches(0, 20, 10, 20));
        assert!(!target_matches(10, 0, 10, 20));
        assert!(!target_matches(10, 20, 0, 20));
        assert!(!target_matches(10, 20, 10, 0));
        assert!(!target_matches(10, 20, 11, 20));
        assert!(!target_matches(10, 20, 10, 21));
        assert!(!target_still_focused(0, 20));
        assert!(!target_still_focused(10, 0));
    }
}
