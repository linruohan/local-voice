use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
};

pub fn foreground_id() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

pub fn focused_control() -> isize {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_null() {
            return 0;
        }
        let thread = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(thread, &mut info) == 0 || info.hwndFocus.is_null() {
            return 0;
        }
        info.hwndFocus as isize
    }
}
