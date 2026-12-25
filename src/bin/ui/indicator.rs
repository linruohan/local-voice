//! Transparent recording badge that follows the cursor.

pub(super) struct Overlay {
    #[cfg(windows)]
    hwnd: windows_sys::Win32::Foundation::HWND,
}

impl Overlay {
    pub(super) fn show(opacity: f32) -> Option<Self> {
        platform::show(opacity)
    }

    pub(super) fn refresh(&self, opacity: f32) {
        platform::refresh(self, opacity);
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        platform::hide(self);
    }
}

/// Warm-orange microphone on a clear background, `size` × `size` premultiplied BGRA.
pub(super) fn mic_pixels(size: u32, opacity: f32) -> Vec<u8> {
    let size = size.max(1);
    let opacity = opacity.clamp(0.0, 1.0);
    let mut pixels = vec![0u8; size as usize * size as usize * 4];
    let scale = size as f32 / 45.0;
    for y in 0..size {
        for x in 0..size {
            let px = (x as f32 + 0.5) / scale;
            let py = (y as f32 + 0.5) / scale;
            let cover = mic_coverage(px, py);
            if cover <= 0.0 {
                continue;
            }
            let alpha = (cover * opacity * 255.0).round().clamp(0.0, 255.0) as u8;
            if alpha == 0 {
                continue;
            }
            let premul = |channel: u8| ((u16::from(channel) * u16::from(alpha)) / 255) as u8;
            let index = ((y * size + x) * 4) as usize;
            pixels[index] = premul(11);
            pixels[index + 1] = premul(158);
            pixels[index + 2] = premul(245);
            pixels[index + 3] = alpha;
        }
    }
    pixels
}

fn mic_coverage(x: f32, y: f32) -> f32 {
    let capsule = capsule_distance(x, y, 22.5, 9.0, 22.5, 20.5, 5.2);
    let arc = (distance(x, y, 22.5, 21.0) - 9.2).abs() - 1.35;
    let arc = if y + 0.4 < 21.0 { 8.0 } else { arc };
    let stem = capsule_distance(x, y, 22.5, 30.0, 22.5, 35.2, 1.25);
    let base = capsule_distance(x, y, 16.8, 36.4, 28.2, 36.4, 1.25);
    let dist = capsule.min(arc).min(stem).min(base);
    (0.65 - dist).clamp(0.0, 1.0)
}

fn capsule_distance(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) -> f32 {
    let vx = x1 - x0;
    let vy = y1 - y0;
    let wx = x - x0;
    let wy = y - y0;
    let len2 = vx * vx + vy * vy;
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0)
    };
    distance(x, y, x0 + vx * t, y0 + vy * t) - radius
}

fn distance(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    let dx = x - cx;
    let dy = y - cy;
    (dx * dx + dy * dy).sqrt()
}

pub(super) fn pulse_opacity(base: f32) -> f32 {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0);
    let wave = ((millis / 80) % 10) as f32 / 10.0;
    let pulse = 0.72 + 0.28 * (1.0 - (wave - 0.5).abs() * 2.0);
    (base * pulse).clamp(0.0, 1.0)
}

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

    use super::{mic_pixels, Overlay};

    pub(super) const CLASS: &[u16] = &[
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

    pub(super) fn show(opacity: f32) -> Option<Overlay> {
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

    pub(super) fn refresh(overlay: &Overlay, opacity: f32) {
        overlay.paint(opacity);
    }

    pub(super) fn hide(overlay: &Overlay) {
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
    use super::Overlay;

    pub(super) fn show(_opacity: f32) -> Option<Overlay> {
        Some(Overlay {})
    }

    pub(super) fn refresh(_overlay: &Overlay, _opacity: f32) {}

    pub(super) fn hide(_overlay: &Overlay) {}
}

#[cfg(test)]
mod tests {
    use super::mic_pixels;

    #[test]
    fn mic_badge_keeps_clear_corners_and_warm_center() {
        let pixels = mic_pixels(45, 1.0);
        assert_eq!(pixels.len(), 45 * 45 * 4);
        assert_eq!(&pixels[0..4], &[0, 0, 0, 0]);
        let center = ((22 * 45 + 22) * 4) as usize;
        assert!(pixels[center + 3] > 200, "mic body should be opaque");
        assert!(
            pixels[center + 2] > pixels[center],
            "mic should be warm orange"
        );
    }

    #[cfg(windows)]
    #[test]
    fn overlay_show_creates_visible_window() {
        let overlay = super::Overlay::show(0.9).expect("overlay window");
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                DispatchMessageW, FindWindowW, IsWindowVisible, PeekMessageW, TranslateMessage,
                MSG, PM_REMOVE,
            };
            let hwnd = FindWindowW(super::platform::CLASS.as_ptr(), std::ptr::null());
            assert!(!hwnd.is_null(), "overlay window should be findable");
            assert_ne!(IsWindowVisible(hwnd), 0);
            let mut msg = MSG {
                hwnd: std::ptr::null_mut(),
                message: 0,
                wParam: 0,
                lParam: 0,
                time: 0,
                pt: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
            };
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        drop(overlay);
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
            let hwnd = FindWindowW(super::platform::CLASS.as_ptr(), std::ptr::null());
            assert!(hwnd.is_null(), "overlay window should hide after drop");
        }
    }
}
