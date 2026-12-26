use super::FieldSnapshot;
use anyhow::{bail, Result};

pub fn focused_control() -> Option<isize> {
    None
}

pub fn snapshot_focus() -> Option<FieldSnapshot> {
    None
}

pub fn snapshot_hwnd(_hwnd: isize) -> Option<FieldSnapshot> {
    None
}

pub fn window_process_id(_hwnd: isize) -> u32 {
    0
}

pub fn take_timeout_diag() -> Option<String> {
    None
}

pub fn input_desktop_available() -> bool {
    true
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

pub fn is_single_line(_hwnd: isize) -> bool {
    false
}

pub fn ime_composing(_hwnd: isize) -> anyhow::Result<bool> {
    Ok(false)
}

pub fn write_block(_hwnd: isize) -> Option<&'static str> {
    None
}

pub fn is_native_control(_hwnd: isize) -> bool {
    false
}

pub fn foreground_process_name() -> Option<String> {
    None
}
