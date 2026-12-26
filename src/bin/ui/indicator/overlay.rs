#[cfg(windows)]
mod platform {
    use std::sync::Once;

    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC,
        SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetSystemMetrics,
        RegisterClassW, ShowWindow, UpdateLayeredWindow, SM_CXSCREEN, SM_CYSCREEN,
        SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    use super::super::pixels::mic_pixels;
    use super::super::Overlay;

    pub(crate) const CLASS: &[u16] = &[
        b'L' as u16,
        b'o' as u16,
        b'c' as u16,
        b'a' as u16,
        b'l' as u16,
        b'V' as u16,
        b'o' as u16,
        b'i' as u16,
        b'c' as u16,
        b'e' as u16,
        b'M' as u16,
        b'i' as u16,
        b'c' as u16,
        0,
    ];

    pub(crate) fn show(opacity: f32) -> Option<Overlay> {
        register_class();
        let size = badge_size();
        let (x, y) = badge_origin(size);
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                CLASS.as_ptr(),
                CLASS.as_ptr(),
                WS_POPUP,
                x,
                y,
                size,
                size,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        let overlay = Overlay { hwnd };
        overlay.paint(opacity);
        unsafe {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        Some(overlay)
    }

    pub(crate) fn refresh(overlay: &Overlay, opacity: f32) {
        overlay.paint(opacity);
    }

    pub(crate) fn hide(overlay: &Overlay) {
        if !overlay.hwnd.is_null() {
            unsafe {
                DestroyWindow(overlay.hwnd);
            }
        }
    }

    impl Overlay {
        fn paint(&self, opacity: f32) {
            let size = badge_size();
            let pixels = mic_pixels(size as u32, opacity);
            let (x, y) = badge_origin(size);
            unsafe {
                present(self.hwnd, x, y, size, &pixels);
            }
        }
    }

    fn badge_size() -> i32 {
        let dpi = unsafe { GetDpiForSystem() } as f32;
        let scale = if dpi > 1.0 { dpi / 96.0 } else { 1.0 };
        (45.0 * scale).round().max(24.0) as i32
    }

    fn badge_origin(size: i32) -> (i32, i32) {
        let mut point = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut point);
        }
        let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        let mut x = point.x + 16;
        let mut y = point.y + 16;
        if x + size > screen_w {
            x = (point.x - size - 8).max(0);
        }
        if y + size > screen_h {
            y = (point.y - size - 8).max(0);
        }
        (x, y)
    }

    fn register_class() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| unsafe {
            let class = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()),
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: CLASS.as_ptr(),
            };
            RegisterClassW(&class);
        });
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe fn present(hwnd: HWND, x: i32, y: i32, size: i32, pixels: &[u8]) {
        let hdc_screen: HDC = GetDC(std::ptr::null_mut());
        if hdc_screen.is_null() {
            return;
        }
        let hdc = CreateCompatibleDC(hdc_screen);
        if hdc.is_null() {
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return;
        }
        let header = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let info = BITMAPINFO {
            bmiHeader: header,
            bmiColors: [std::mem::zeroed()],
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bitmap: HBITMAP = CreateDIBSection(
            hdc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if bitmap.is_null() || bits.is_null() {
            DeleteDC(hdc);
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return;
        }
        if pixels.len() == (size as usize) * (size as usize) * 4 {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
        }
        let previous = SelectObject(hdc, bitmap);
        GdiFlush();
        let destination = POINT { x, y };
        let extent = SIZE { cx: size, cy: size };
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            hwnd,
            hdc_screen,
            &destination,
            &extent,
            hdc,
            &source,
            0 as COLORREF,
            &blend,
            ULW_ALPHA,
        );
        SelectObject(hdc, previous);
        DeleteObject(bitmap);
        DeleteDC(hdc);
        ReleaseDC(std::ptr::null_mut(), hdc_screen);
    }
}

#[cfg(not(windows))]
mod platform {
    use super::super::Overlay;

    pub(crate) fn show(_opacity: f32) -> Option<Overlay> {
        Some(Overlay {})
    }

    pub(crate) fn refresh(_overlay: &Overlay, _opacity: f32) {}

    pub(crate) fn hide(_overlay: &Overlay) {}
}

#[cfg(all(test, windows))]
pub(crate) use platform::CLASS;
pub(super) use platform::{hide, refresh, show};
