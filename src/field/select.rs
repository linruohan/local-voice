use super::{focused_control, selected_text_with_clipboard, write_block};

#[cfg(not(windows))]
use super::stub as platform;
#[cfg(windows)]
use super::windows as platform;

/// Re-read the selection twice within 1.5 s. Focus, process and password state must stay put.
pub fn confirmed_selected_word(allow_clipboard: bool) -> Result<String, &'static str> {
    const STALE: &str = "选区已变化或无法确认，未保存";
    let started = std::time::Instant::now();
    let Some(hwnd) = focused_control() else {
        return Err(STALE);
    };
    if write_block(hwnd).is_some() {
        return Err("密码框或只读框不能选词");
    }
    let pid = platform::window_process_id(hwnd);
    let still_valid = || {
        started.elapsed() < std::time::Duration::from_millis(1_500)
            && focused_control() == Some(hwnd)
            && platform::window_process_id(hwnd) == pid
            && write_block(hwnd).is_none()
    };
    let read = || {
        selected_text_with_clipboard(allow_clipboard)
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
    };
    if !still_valid() {
        return Err(STALE);
    }
    let Some(term) = read() else {
        return Err("请先选中一个 2–32 字的短词");
    };
    std::thread::sleep(std::time::Duration::from_millis(30));
    if !still_valid() {
        return Err(STALE);
    }
    match read() {
        Some(again) if again == term && still_valid() => Ok(term),
        Some(_) => Err(STALE),
        None => Err(STALE),
    }
}
