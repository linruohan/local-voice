//! Read and, when it is safe, rewrite the focused Windows text field.
//!
//! Native Edit and Rich Edit controls expose the whole buffer, caret and
//! selection. Password boxes are refused before any text is read. Other
//! controls can still yield a selection through a temporary copy.

use anyhow::Result;

#[derive(Debug, Clone)]
pub struct FieldSnapshot {
    pub hwnd: isize,
    pub text: String,
    pub sel_start: usize,
    pub sel_end: usize,
    pub native: bool,
}

impl FieldSnapshot {
    pub fn selected(&self) -> &str {
        slice_utf16(&self.text, self.sel_start, self.sel_end)
    }

    /// Nearby text around the caret: about 1,536 UTF-16 units before and 512 after,
    /// then the last 1,024 characters of that window.
    pub fn nearby(&self) -> String {
        nearby_window(&self.text, self.sel_end)
    }
}

pub fn snapshot_focus() -> Option<FieldSnapshot> {
    platform::snapshot_focus()
}

pub fn selected_text() -> Option<String> {
    selected_text_with_clipboard(true)
}

pub fn selected_text_with_clipboard(allow_clipboard: bool) -> Option<String> {
    if let Some(snapshot) = snapshot_focus() {
        let selected = snapshot.selected().trim();
        if !selected.is_empty() {
            return Some(selected.to_string());
        }
        if snapshot.native {
            return None;
        }
    }
    if allow_clipboard {
        let target = snapshot_focus().map(|snapshot| snapshot.hwnd).unwrap_or(0);
        platform::copy_selection(target)
    } else {
        None
    }
}

pub fn nearby_context() -> Option<String> {
    snapshot_focus()
        .filter(|snapshot| snapshot.native)
        .map(|snapshot| snapshot.nearby())
        .filter(|text| !text.trim().is_empty())
}

pub fn replace_native_selection(hwnd: isize, start: usize, end: usize, text: &str) -> Result<()> {
    platform::replace_native_selection(hwnd, start, end, text)
}

pub fn text_still_contains(hwnd: isize, needle: &str) -> bool {
    platform::text_still_contains(hwnd, needle)
}

pub fn focus_window(hwnd: isize) -> bool {
    platform::focus_window(hwnd)
}

pub fn native_text(hwnd: isize) -> Option<String> {
    platform::native_text(hwnd)
}

pub fn code_editor_focused() -> bool {
    platform::foreground_process_name()
        .map(|name| is_code_process(&name))
        .unwrap_or(false)
}

/// Foreground process file name, such as `notepad.exe`. Empty when unknown.
pub fn foreground_app() -> String {
    platform::foreground_process_name().unwrap_or_default()
}

const CODE_PROCESSES: &[&str] = &[
    "code.exe",
    "cursor.exe",
    "devenv.exe",
    "idea64.exe",
    "pycharm64.exe",
    "webstorm64.exe",
    "goland64.exe",
    "clion64.exe",
    "rider64.exe",
    "sublime_text.exe",
    "notepad++.exe",
    "windowsterminal.exe",
    "wt.exe",
    "powershell.exe",
    "pwsh.exe",
    "cmd.exe",
    "windsurf.exe",
    "mintty.exe",
    "wezterm-gui.exe",
    "alacritty.exe",
];

pub fn is_code_process(name: &str) -> bool {
    let file = name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase();
    CODE_PROCESSES.iter().any(|item| *item == file)
}

/// Names written just before a title, such as `秦海洋老师`.
pub fn titled_names(text: &str) -> Vec<String> {
    const TITLES: &[&str] = &["先生", "女士", "老师", "医生", "教授", "同学"];
    const SURNAMES: &str = "王李张刘陈杨黄赵周吴徐孙马胡朱郭何高林郑梁谢唐许韩曹邓彭萧曾覃秦";
    let chars: Vec<char> = text.chars().collect();
    let mut names = Vec::new();
    for index in 0..chars.len() {
        if !SURNAMES.contains(chars[index]) {
            continue;
        }
        for len in 2..=3 {
            if index + len > chars.len() {
                break;
            }
            let name: String = chars[index..index + len].iter().collect();
            if !name.chars().all(is_cjk_char) {
                break;
            }
            let rest: String = chars[index + len..].iter().take(2).collect();
            let titled = TITLES.iter().any(|title| rest.starts_with(title))
                || rest.starts_with("说：")
                || rest.starts_with("说:");
            if titled && !names.iter().any(|known| known == &name) {
                names.push(name);
            }
        }
    }
    names
}

/// If only the just-typed span changed, return the edited span.
pub fn replaced_span(before: &str, after: &str, spoken: &str) -> Option<String> {
    let spoken = spoken.trim();
    if spoken.is_empty() || before == after {
        return None;
    }
    if before.matches(spoken).count() != 1 {
        return None;
    }
    let at = before.rfind(spoken)?;
    let prefix = &before[..at];
    let suffix = &before[at + spoken.len()..];
    if !after.starts_with(prefix) || !after.ends_with(suffix) {
        return None;
    }
    if after.len() < prefix.len() + suffix.len() {
        return None;
    }
    let mid = &after[prefix.len()..after.len() - suffix.len()];
    if mid == spoken || mid.trim().is_empty() {
        return None;
    }
    if mid.chars().count() > spoken.chars().count() + 24 {
        return None;
    }
    Some(mid.to_string())
}

/// Wait until the same field edit is seen twice, at least 500 ms apart.
#[derive(Debug, Default)]
pub struct StableEdit {
    candidate: String,
    since: Option<std::time::Instant>,
}

impl StableEdit {
    pub fn ready(&mut self, original: &str, observed: &str, now: std::time::Instant) -> bool {
        if observed == original || observed.is_empty() {
            self.candidate.clear();
            self.since = None;
            false
        } else if self.candidate != observed {
            self.candidate = observed.to_string();
            self.since = Some(now);
            false
        } else if self.since.is_some_and(|start| {
            now.saturating_duration_since(start) >= std::time::Duration::from_millis(500)
        }) {
            self.since = None;
            true
        } else {
            false
        }
    }
}

pub fn ascii_terms(terms: &[String], limit: usize) -> Vec<String> {
    terms
        .iter()
        .filter(|term| term.chars().count() > 1 && term.chars().any(|ch| ch.is_ascii_alphabetic()))
        .take(limit)
        .cloned()
        .collect()
}

fn is_cjk_char(ch: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&ch)
}

fn slice_utf16(text: &str, start: usize, end: usize) -> &str {
    let units: Vec<u16> = text.encode_utf16().collect();
    let start = start.min(units.len());
    let end = end.min(units.len()).max(start);
    let prefix = String::from_utf16_lossy(&units[..start]);
    let mid = String::from_utf16_lossy(&units[start..end]);
    let start_bytes = prefix.len();
    let end_bytes = start_bytes + mid.len();
    if end_bytes <= text.len()
        && text.is_char_boundary(start_bytes)
        && text.is_char_boundary(end_bytes)
    {
        &text[start_bytes..end_bytes]
    } else {
        ""
    }
}

fn nearby_window(text: &str, caret_utf16: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let caret = caret_utf16.min(units.len());
    let start = caret.saturating_sub(1_536);
    let end = (caret + 512).min(units.len());
    let window = String::from_utf16_lossy(&units[start..end]);
    let chars: Vec<char> = window.chars().collect();
    if chars.len() <= 1_024 {
        window
    } else {
        chars[chars.len() - 1_024..].iter().collect()
    }
}

/// Dictionary terms that already appear in the nearby field text, plus titled names.
/// Closer mentions win: the last occurrence in the caret window ranks first.
pub fn context_terms(nearby: &str, terms: &[String], limit: usize) -> Vec<String> {
    let mut picked = titled_names(nearby);
    picked.truncate(limit);
    let folded = nearby.to_lowercase();
    let mut hits: Vec<(usize, String)> = Vec::new();
    for term in terms {
        if term.chars().count() < 2 || picked.iter().any(|known| known == term) {
            continue;
        }
        let key = term.to_lowercase();
        if let Some(at) = folded.rfind(&key) {
            hits.push((at, term.clone()));
        }
    }
    hits.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    for (_, term) in hits {
        if picked.len() >= limit {
            break;
        }
        if !picked.iter().any(|known| known == &term) {
            picked.push(term);
        }
    }
    picked
}

#[cfg(windows)]
mod platform {
    use super::FieldSnapshot;
    use anyhow::{bail, Result};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
        GetClipboardFormatNameW, GetClipboardOwner, GetClipboardSequenceNumber, OpenClipboard,
        SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_REPLACESEL, EM_SETSEL};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW,
        GetWindowThreadProcessId, SendMessageW, SetForegroundWindow, GUITHREADINFO, GWL_STYLE,
        WM_GETTEXT, WM_GETTEXTLENGTH,
    };

    const ES_PASSWORD: i32 = 0x0020;

    pub fn snapshot_focus() -> Option<FieldSnapshot> {
        unsafe {
            let hwnd = focused_hwnd()?;
            if is_password(hwnd) {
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
            SendMessageW(
                hwnd,
                EM_GETSEL,
                &mut start as *mut u32 as usize,
                &mut end as *mut u32 as isize,
            );
            Some(FieldSnapshot {
                hwnd: hwnd as isize,
                text,
                sel_start: start as usize,
                sel_end: end as usize,
                native: true,
            })
        }
    }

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
                if target != 0
                    && unsafe { focused_hwnd() }.map(|hwnd| hwnd as isize) != Some(target)
                {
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
                    continue;
                }
                if !blob.bytes.is_empty() {
                    std::ptr::copy_nonoverlapping(blob.bytes.as_ptr(), ptr, blob.bytes.len());
                }
                GlobalUnlock(handle);
                SetClipboardData(blob.format, handle as HANDLE);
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

    pub fn replace_native_selection(
        hwnd: isize,
        start: usize,
        end: usize,
        text: &str,
    ) -> Result<()> {
        unsafe {
            let hwnd = hwnd as HWND;
            if hwnd.is_null() || !is_native_edit(hwnd) || is_password(hwnd) {
                bail!("当前输入框不能安全改写选区");
            }
            SetForegroundWindow(hwnd);
            SendMessageW(hwnd, EM_SETSEL, start, end as isize);
            let mut wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            SendMessageW(hwnd, EM_REPLACESEL, 1, wide.as_mut_ptr() as isize);
        }
        Ok(())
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

    pub fn focus_window(hwnd: isize) -> bool {
        unsafe { SetForegroundWindow(hwnd as HWND) != 0 }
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

    unsafe fn focused_hwnd() -> Option<HWND> {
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
        let len = SendMessageW(hwnd, WM_GETTEXTLENGTH, 0, 0);
        if len < 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = SendMessageW(hwnd, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize);
        if copied < 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..copied as usize]))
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
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 {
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
}

#[cfg(not(windows))]
mod platform {
    use super::FieldSnapshot;
    use anyhow::{bail, Result};

    pub fn snapshot_focus() -> Option<FieldSnapshot> {
        None
    }

    pub fn copy_selection(_target: isize) -> Option<String> {
        None
    }

    pub fn replace_native_selection(
        _hwnd: isize,
        _start: usize,
        _end: usize,
        _text: &str,
    ) -> Result<()> {
        bail!("改写选区需要 Windows")
    }

    pub fn text_still_contains(_hwnd: isize, _needle: &str) -> bool {
        false
    }

    pub fn focus_window(_hwnd: isize) -> bool {
        false
    }

    pub fn native_text(_hwnd: isize) -> Option<String> {
        None
    }

    pub fn foreground_process_name() -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearby_window_keeps_the_caret_neighborhood() {
        let text = "前文提到秦海洋老师，后面还有别的话";
        let caret = "前文提到秦海洋".encode_utf16().count();
        let nearby = nearby_window(text, caret);
        assert!(nearby.contains("秦海洋"));
        let picked = context_terms(&nearby, &["秦海洋".to_string(), "Redis".to_string()], 8);
        assert_eq!(picked, vec!["秦海洋".to_string()]);
        assert_eq!(
            replaced_span("请打开剑客模式", "请打开健客模式", "剑客模式").as_deref(),
            Some("健客模式")
        );
        assert!(replaced_span("剑客剑客", "健客剑客", "剑客").is_none());
        let mut stable = StableEdit::default();
        let start = std::time::Instant::now();
        assert!(!stable.ready("原稿", "中间态", start));
        assert!(!stable.ready(
            "原稿",
            "中间态",
            start + std::time::Duration::from_millis(200)
        ));
        assert!(stable.ready(
            "原稿",
            "中间态",
            start + std::time::Duration::from_millis(500)
        ));
        let ranked = context_terms(
            "先说 Redis，再说一遍秦海洋",
            &["Redis".to_string(), "秦海洋".to_string()],
            8,
        );
        assert_eq!(ranked, vec!["秦海洋".to_string(), "Redis".to_string()]);
    }

    #[test]
    fn titled_names_and_span_edits_stay_local() {
        assert_eq!(
            titled_names("请秦海洋老师看一下"),
            vec!["秦海洋".to_string()]
        );
        assert_eq!(
            replaced_span("前文三点开会", "前文四点开会", "三点开会"),
            Some("四点开会".to_string())
        );
        assert_eq!(
            replaced_span("前文三点开会后面", "改了前文三点开会后面", "三点开会"),
            None
        );
        assert!(is_code_process(r"C:\Program Files\Cursor\Cursor.exe"));
        assert!(is_code_process("windsurf.exe"));
        assert!(!is_code_process("notepad.exe"));
        assert_eq!(
            titled_names("秦海洋说：先看这里"),
            vec!["秦海洋".to_string()]
        );
        assert_eq!(
            ascii_terms(&["Redis".to_string(), "秦海洋".to_string()], 4),
            vec!["Redis".to_string()]
        );
    }
}
