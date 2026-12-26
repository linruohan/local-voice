use std::time::Instant;

use super::{log_line, VoiceApp};

impl VoiceApp {
    pub(super) fn press_redo(&mut self) {
        if self.runtime.last_typed.is_empty() {
            self.status = "还没有可重说的上一段".to_string();
            return;
        }
        if !local_voice::insert::target_still_focused(
            self.typing.type_focus,
            self.typing.type_control,
        ) {
            self.status = "焦点已离开，保留上一段".to_string();
            return;
        }
        let Some(hwnd) = self.runtime.last_field else {
            self.status = "当前输入框不能核对原文，保留上一段".to_string();
            return;
        };
        if !local_voice::field::text_still_contains(hwnd, &self.runtime.last_typed) {
            self.status = "原文已改动，保留上一段".to_string();
            return;
        }
        self.runtime.redo_mode = true;
        self.runtime.snippet_mode = false;
        self.press();
    }

    pub(super) fn press_snippet(&mut self) {
        self.runtime.snippet_mode = true;
        self.runtime.redo_mode = false;
        self.press();
    }

    pub(super) fn release(&mut self) {
        log_line(&self.home, "stop capture");
        self.runtime.last_activity = Instant::now();
        if !self.runtime.recording {
            self.runtime.show_indicator = false;
            return;
        }
        let released = self
            .runtime
            .session
            .as_ref()
            .map(|session| session.release())
            .unwrap_or(true);
        if !released {
            self.runtime.recording = false;
            self.runtime.show_indicator = false;
            self.status = "识别会话已退出，这次听写没有定稿".to_string();
            return;
        }
        self.runtime.recording = false;
        self.runtime.show_indicator = false;
        self.status = "已停止".to_string();
    }
}
