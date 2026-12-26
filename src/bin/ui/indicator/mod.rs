//! Transparent recording badge that follows the cursor.

pub(super) struct Overlay {
    #[cfg(windows)]
    hwnd: windows_sys::Win32::Foundation::HWND,
}

impl Overlay {
    pub(super) fn show(opacity: f32) -> Option<Self> {
        overlay::show(opacity)
    }

    pub(super) fn refresh(&self, opacity: f32) {
        overlay::refresh(self, opacity);
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        overlay::hide(self);
    }
}

mod overlay;
mod pixels;
#[cfg(all(test, windows))]
pub(crate) use overlay::CLASS;
#[cfg(test)]
pub(crate) use pixels::mic_pixels;
pub(super) use pixels::pulse_opacity;

#[cfg(test)]
mod tests;
