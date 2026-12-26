use local_voice::insert;

pub(crate) use super::typewrite_native::native_watch_ok;
use super::{TypeCmd, VoiceApp};

impl VoiceApp {
    pub(super) fn bump_type_generation(&self) {
        self.typing
            .type_generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub(super) fn type_live(&mut self, text: &str) {
        if insert::foreground_blocks_typing() {
            self.typing.live_type_ok = false;
            return;
        }
        if !insert::target_focused_now(self.typing.type_focus, self.typing.type_control) {
            // A one-shot miss is retried on the typing thread. Only give up
            // here when the captured handles themselves are unreadable.
            if self.typing.type_focus == 0 || self.typing.type_control == 0 {
                self.typing.live_type_ok = false;
                self.status = "焦点读不到，停止上屏".to_string();
                return;
            }
        }
        self.enqueue_type(TypeCmd::Live(text.to_string()));
    }
}
