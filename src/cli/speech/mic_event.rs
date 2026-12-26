use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use local_voice::mic::{Event, Session, SessionConfig};

pub(super) fn start_session(
    config: SessionConfig,
    toggle_without_key: bool,
    activity: Arc<AtomicU64>,
    ready_flag: Arc<AtomicBool>,
) -> Arc<Session> {
    Arc::new(Session::start(config, toggle_without_key, move |event| {
        activity.store(super::super::now_millis(), Ordering::Relaxed);
        match event {
            Event::Ready => {
                ready_flag.store(true, Ordering::Relaxed);
                eprintln!("ready");
            }
            Event::Status(message) => {
                if message == "模型已卸载" {
                    ready_flag.store(false, Ordering::Relaxed);
                }
                eprintln!("{message}");
            }
            Event::Partial(text) => eprint!("\r{text:<80}"),
            Event::Final(text) => {
                eprint!("\r{:<80}\r", "");
                println!("{text}");
            }
            Event::Error(message) => eprintln!("error: {message}"),
            Event::Stopped => eprintln!("[stopped]"),
            Event::Version(_) => {}
        }
    }))
}
