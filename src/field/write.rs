use anyhow::Result;

use super::utf16::slice_utf16;
use super::{replace_native_selection, snapshot_hwnd};

/// Replace the previously typed suffix in a native edit, keeping the caret after `next`.
pub fn replace_native_typed(hwnd: isize, previous: &str, next: &str) -> Result<()> {
    let Some(snapshot) = snapshot_hwnd(hwnd).filter(|item| item.native) else {
        anyhow::bail!("原文读不到，已停止上屏");
    };
    replace_native_typed_from(&snapshot, previous, next)
}

/// Same as [`replace_native_typed`], using a snapshot the caller already read.
pub fn replace_native_typed_from(
    snapshot: &super::FieldSnapshot,
    previous: &str,
    next: &str,
) -> Result<()> {
    if !snapshot.native {
        anyhow::bail!("原文读不到，已停止上屏");
    }
    let caret = snapshot.sel_end;
    let prev_len = previous.encode_utf16().count();
    if caret < prev_len {
        anyhow::bail!("原文已改动，已停止上屏");
    }
    let start = caret - prev_len;
    if slice_utf16(&snapshot.text, start, caret) != previous {
        anyhow::bail!("原文已改动，已停止上屏");
    }
    replace_native_selection(snapshot.hwnd, start, caret, next)
}

/// Document text expected after replacing `previous` with `next` at `caret`.
pub fn expected_after_typed(
    before: &str,
    caret_utf16: usize,
    previous: &str,
    next: &str,
) -> Option<String> {
    let units: Vec<u16> = before.encode_utf16().collect();
    let caret = caret_utf16.min(units.len());
    let prev: Vec<u16> = previous.encode_utf16().collect();
    let start = if prev.is_empty() {
        caret
    } else {
        if caret < prev.len() {
            return None;
        }
        let start = caret - prev.len();
        if units[start..caret] != prev {
            return None;
        }
        start
    };
    let mut out = units[..start].to_vec();
    out.extend(next.encode_utf16());
    out.extend_from_slice(&units[caret..]);
    String::from_utf16(&out).ok()
}

/// Caret UTF-16 offset after replacing `previous` with `next` at `caret`.
pub fn expected_caret_after_typed(
    before: &str,
    caret_utf16: usize,
    previous: &str,
    next: &str,
) -> Option<usize> {
    expected_after_typed(before, caret_utf16, previous, next)?;
    let caret = caret_utf16.min(before.encode_utf16().count());
    let start = caret.saturating_sub(previous.encode_utf16().count());
    Some(start + next.encode_utf16().count())
}

/// Retry the post-write native read until the document and caret match, or 300 ms pass.
pub fn verify_native_write(
    hwnd: isize,
    expected: &str,
    caret_utf16: usize,
) -> Result<(), &'static str> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(300);
    loop {
        match snapshot_hwnd(hwnd) {
            Some(snapshot)
                if snapshot.text == expected
                    && snapshot.sel_start == caret_utf16
                    && snapshot.sel_end == caret_utf16 =>
            {
                return Ok(());
            }
            current => {
                if std::time::Instant::now() >= deadline {
                    return match current {
                        Some(_) => Err("上屏结果与预期不一致，已停止上屏"),
                        None => Err("原文读不到，已停止上屏"),
                    };
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
        }
    }
}

/// Native documents must still match the last text this session observed.
pub fn native_document_matches(expected: &str, current: Option<&str>) -> Result<(), &'static str> {
    match current {
        Some(text) if text == expected => Ok(()),
        Some(_) => Err("原文已改动，已停止上屏"),
        None => Err("原文读不到，已停止上屏"),
    }
}
