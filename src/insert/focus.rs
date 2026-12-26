/// Foreground window identity, used to stop live typing after a focus change.
pub fn foreground_id() -> isize {
    super::platform::foreground_id()
}

/// Focused control inside the foreground window. `0` means the query failed.
pub fn focused_control() -> isize {
    super::platform::focused_control()
}

/// Top-level window and focused control captured together.
pub fn capture_target() -> (isize, isize) {
    (foreground_id(), focused_control())
}

/// One-shot focus check with no retry. The UI thread uses this so a draft
/// update cannot stall hotkey handling.
pub fn target_focused_now(window: isize, control: isize) -> bool {
    target_matches(window, control, foreground_id(), focused_control())
}

/// True only when both handles were readable and still match the live focus.
/// A brief mismatch is retried for about 300 ms before typing stops.
pub fn target_still_focused(window: isize, control: isize) -> bool {
    if window == 0 || control == 0 {
        return false;
    }
    let deadline = std::time::Instant::now() + FOCUS_RETRY_DEADLINE;
    loop {
        if target_matches(window, control, foreground_id(), focused_control()) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(FOCUS_RETRY_INTERVAL);
    }
}

const FOCUS_RETRY_DEADLINE: std::time::Duration = std::time::Duration::from_millis(300);
const FOCUS_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(30);

pub(crate) fn target_matches(
    window: isize,
    control: isize,
    now_window: isize,
    now_control: isize,
) -> bool {
    window != 0
        && control != 0
        && now_window != 0
        && now_control != 0
        && now_window == window
        && now_control == control
}
