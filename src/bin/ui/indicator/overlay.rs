#[cfg(windows)]
mod platform {
    use std::sync::Once;

    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC,
        SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetSystemMetrics,
        RegisterClassW, ShowWindow, UpdateLayeredWindow, SM_CXSCREEN, SM_CYSCREEN,
        SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    use super::super::pixels::MicMask;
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

    /// One overlay window and its reusable drawing resources: the glyph
    /// coverage is computed once per badge size and the DC + DIB are kept
    /// for the life of the window, so a pulse refresh only scales the alpha
    /// into the same bitmap.
    pub(crate) struct Window {
        hwnd: HWND,
        mask: MicMask,
        pixels: Vec<u8>,
        gdi: Option<Gdi>,
    }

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
        let mut window = Window {
            hwnd,
            mask: MicMask::new(size as u32),
            pixels: vec![0u8; (size as usize) * (size as usize) * 4],
            gdi: None,
        };
        window.paint(opacity);
        unsafe {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        Some(Overlay { window })
    }

    pub(crate) fn refresh(overlay: &mut Overlay, opacity: f32) {
        overlay.window.paint(opacity);
    }

    impl Drop for Window {
        fn drop(&mut self) {
            if !self.hwnd.is_null() {
                unsafe {
                    DestroyWindow(self.hwnd);
                }
            }
        }
    }

    impl Window {
        fn paint(&mut self, opacity: f32) {
            let size = self.mask.size() as i32;
            self.mask.pixels_into(opacity, &mut self.pixels);
            if self.gdi.is_none() {
                self.gdi = Gdi::new(size);
            }
            let Some(gdi) = self.gdi.as_ref() else {
                return;
            };
            let (x, y) = badge_origin(size);
            unsafe {
                present(self.hwnd, gdi, x, y, size, &self.pixels);
            }
        }
    }

    /// Screen-compatible DC with one 32-bit top-down DIB selected into it,
    /// plus the screen DC `UpdateLayeredWindow` is given as its destination.
    struct Gdi {
        screen: HDC,
        hdc: HDC,
        bitmap: HBITMAP,
        previous: HGDIOBJ,
        bits: *mut u8,
    }

    impl Gdi {
        fn new(size: i32) -> Option<Self> {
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
                bmiColors: unsafe { [std::mem::zeroed()] },
            };
            unsafe {
                let screen: HDC = GetDC(std::ptr::null_mut());
                if screen.is_null() {
                    return None;
                }
                let hdc = CreateCompatibleDC(screen);
                if hdc.is_null() {
                    ReleaseDC(std::ptr::null_mut(), screen);
                    return None;
                }
                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                let bitmap = CreateDIBSection(
                    hdc,
                    &info,
                    DIB_RGB_COLORS,
                    &mut bits,
                    std::ptr::null_mut(),
                    0,
                );
                if bitmap.is_null() || bits.is_null() {
                    if !bitmap.is_null() {
                        DeleteObject(bitmap);
                    }
                    DeleteDC(hdc);
                    ReleaseDC(std::ptr::null_mut(), screen);
                    return None;
                }
                let previous = SelectObject(hdc, bitmap);
                Some(Self {
                    screen,
                    hdc,
                    bitmap,
                    previous,
                    bits: bits.cast::<u8>(),
                })
            }
        }
    }

    impl Drop for Gdi {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.hdc, self.previous);
                DeleteObject(self.bitmap);
                DeleteDC(self.hdc);
                ReleaseDC(std::ptr::null_mut(), self.screen);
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

    unsafe fn present(hwnd: HWND, gdi: &Gdi, x: i32, y: i32, size: i32, pixels: &[u8]) {
        let len = (size as usize) * (size as usize) * 4;
        if pixels.len() != len {
            return;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), gdi.bits, len);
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
            gdi.screen,
            &destination,
            &extent,
            gdi.hdc,
            &source,
            0 as COLORREF,
            &blend,
            ULW_ALPHA,
        );
    }
}

#[cfg(not(windows))]
mod platform {
    use super::super::Overlay;

    pub(crate) fn show(_opacity: f32) -> Option<Overlay> {
        Some(Overlay {})
    }

    pub(crate) fn refresh(_overlay: &mut Overlay, _opacity: f32) {}
}

#[cfg(windows)]
pub(super) use platform::Window;
#[cfg(all(test, windows))]
pub(crate) use platform::CLASS;
pub(super) use platform::{refresh, show};
