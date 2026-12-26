use super::{nearby_window, slice_utf16};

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
