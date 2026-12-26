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
            DispatchMessageW, FindWindowW, IsWindowVisible, PeekMessageW, TranslateMessage, MSG,
            PM_REMOVE,
        };
        let hwnd = FindWindowW(super::CLASS.as_ptr(), std::ptr::null());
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
        let hwnd = FindWindowW(super::CLASS.as_ptr(), std::ptr::null());
        assert!(hwnd.is_null(), "overlay window should hide after drop");
    }
}
