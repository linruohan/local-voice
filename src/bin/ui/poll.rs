use std::sync::Arc;
use std::time::{Duration, Instant};

use local_voice::insert;

use super::{log_line, VoiceApp};

impl VoiceApp {
    pub(super) fn poll_uipi(&mut self) {
        if self.runtime.uipi_checked_at.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.runtime.uipi_checked_at = Instant::now();
        if !insert::is_elevated() && insert::foreground_blocks_typing() {
            if !self.runtime.uipi_warned {
                self.status =
                    "目标窗口以管理员身份运行，请在托盘菜单选择「以管理员身份重启」".to_string();
                self.runtime.uipi_warned = true;
            }
        } else {
            self.runtime.uipi_warned = false;
        }
    }

    pub(super) fn poll_user_activity(&mut self) {
        if !local_voice::hotkey::take_user_activity() {
            return;
        }
        if self.typing.live_type_ok && (self.runtime.recording || !self.runtime.partial.is_empty())
        {
            self.typing.live_type_ok = false;
            self.typing.live_draft.reset();
            self.status = "检测到键盘或鼠标操作，停止改写已上屏的草稿".to_string();
        }
    }

    pub(super) fn flush_stable_draft(&mut self) {
        if !(self.runtime.mic_source
            && self.settings.typing.type_at_cursor
            && self.typing.live_type_ok)
        {
            return;
        }
        if let Some(text) = self.typing.live_draft.flush(Instant::now()) {
            self.type_live(&text);
        } else if self.typing.live_draft.pending() {
            self.schedule_stable_flush();
        }
    }

    pub(super) fn schedule_stable_flush(&self) {
        if self
            .runtime
            .stable_flush_armed
            .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return;
        }
        let waker = self.waker.clone();
        let armed = Arc::clone(&self.runtime.stable_flush_armed);
        std::thread::spawn(move || {
            std::thread::sleep(local_voice::stability::STABLE_AFTER);
            armed.store(false, std::sync::atomic::Ordering::SeqCst);
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    pub(super) fn poll_timeout_diag(&mut self) {
        if let Some(line) = local_voice::field::take_timeout_diag() {
            log_line(&self.home, &line);
        }
    }

    pub(super) fn poll_desktop(&mut self) {
        if self.runtime.recording && !local_voice::field::input_desktop_available() {
            self.cancel_dictation();
            self.status = "桌面已切换，已结束这次听写".to_string();
        }
    }

    pub(super) fn poll_recent_scope(&mut self) {
        if self.runtime.recent_said.is_empty() {
            return;
        }
        if self.runtime.recent_scope_checked_at.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.runtime.recent_scope_checked_at = Instant::now();
        let app = local_voice::field::foreground_app();
        if !self.learning_allowed(&app) {
            self.runtime.recent_said.clear();
        }
    }
}
