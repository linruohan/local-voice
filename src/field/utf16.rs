pub(super) fn slice_utf16(text: &str, start: usize, end: usize) -> &str {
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

pub(super) fn nearby_window(text: &str, caret_utf16: usize) -> String {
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
