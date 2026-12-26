use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use local_voice::mic::Session;

pub(super) fn idle_unload_loop(
    session: &Arc<Session>,
    idle_unload_seconds: u32,
    engine_ready: &AtomicBool,
    last_activity: &AtomicU64,
) {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        if idle_unload_seconds == 0
            || session.is_recording()
            || !engine_ready.load(Ordering::Relaxed)
        {
            continue;
        }
        let idle_ms =
            super::super::now_millis().saturating_sub(last_activity.load(Ordering::Relaxed));
        if idle_ms >= u64::from(idle_unload_seconds) * 1_000 {
            let _ = session.unload();
            last_activity.store(super::super::now_millis(), Ordering::Relaxed);
        }
    }
}
