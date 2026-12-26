use super::VoiceApp;

impl VoiceApp {
    pub(super) fn press_focus(&mut self) {
        let (window, control) = local_voice::insert::capture_target();
        self.typing.type_focus = window;
        self.typing.type_control = control;
        self.typing
            .type_target
            .0
            .store(window, std::sync::atomic::Ordering::Relaxed);
        self.typing
            .type_target
            .1
            .store(control, std::sync::atomic::Ordering::Relaxed);
        self.typing.live_draft.reset();
        let _ = local_voice::hotkey::take_user_activity();
        *self
            .typing
            .type_native
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        if window == 0 || control == 0 {
            self.typing.live_type_ok = false;
            self.status = "焦点读不到，停止上屏".to_string();
        } else if let Some(reason) = local_voice::field::write_block(control) {
            self.typing.live_type_ok = false;
            self.status = reason.to_string();
        } else if local_voice::field::is_native_control(control) {
            match local_voice::field::native_text(control) {
                Some(text) => {
                    *self
                        .typing
                        .type_native
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((control, text));
                    if self.runtime.redo_mode || self.runtime.snippet_mode {
                        self.typing.live_type_ok = false;
                    } else {
                        self.typing.live_type_ok = true;
                        self.enqueue_type(super::TypeCmd::Reset);
                    }
                }
                None => {
                    self.typing.live_type_ok = false;
                    self.status = "原文读不到，停止上屏".to_string();
                }
            }
        } else if self.runtime.redo_mode || self.runtime.snippet_mode {
            self.typing.live_type_ok = false;
        } else {
            self.typing.live_type_ok = true;
            self.enqueue_type(super::TypeCmd::Reset);
        }
    }
}
