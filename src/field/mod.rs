//! Read and, when it is safe, rewrite the focused Windows text field.
//!
//! Native Edit and Rich Edit controls expose the whole buffer, caret and
//! selection. Password boxes are refused before any text is read. Password
//! and read-only native edits also refuse injected typing. Other controls
//! can still yield a selection through a temporary copy.

use anyhow::Result;

mod snapshot;
pub use snapshot::FieldSnapshot;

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

/// True when a native edit accepts only one line.
pub fn is_single_line(hwnd: isize) -> bool {
    platform::is_single_line(hwnd)
}

/// True when the control still has an IME composition or result string.
pub fn ime_composing(hwnd: isize) -> anyhow::Result<bool> {
    platform::ime_composing(hwnd)
}

pub fn snapshot_hwnd(hwnd: isize) -> Option<FieldSnapshot> {
    platform::snapshot_hwnd(hwnd)
}

pub fn focused_control() -> Option<isize> {
    platform::focused_control()
}

pub fn take_timeout_diag() -> Option<String> {
    platform::take_timeout_diag()
}

/// False when the interactive desktop is locked or switched away.
pub fn input_desktop_available() -> bool {
    platform::input_desktop_available()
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

/// Password or read-only native edits must not receive injected typing.
pub fn write_block(hwnd: isize) -> Option<&'static str> {
    platform::write_block(hwnd)
}

pub fn is_native_control(hwnd: isize) -> bool {
    platform::is_native_control(hwnd)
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

mod code;
pub use code::is_code_process;

mod names;
mod select;
mod span;
mod text;
mod utf16;
mod write;
pub use names::{ascii_terms, context_terms, titled_names};
pub use select::confirmed_selected_word;
pub use span::{replaced_span, SpanPrint};
pub use text::StableEdit;
use utf16::{nearby_window, slice_utf16};
pub use write::{
    expected_after_typed, expected_caret_after_typed, native_document_matches,
    replace_native_typed, replace_native_typed_from, verify_native_write,
};

#[cfg(not(windows))]
mod stub;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use stub as platform;
#[cfg(windows)]
use windows as platform;
