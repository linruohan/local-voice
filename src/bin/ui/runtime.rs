use std::sync::mpsc;

use local_voice::insert;

use super::{log_line, BackgroundJob, CaptureTarget, TypeCmd, VoiceApp};

impl VoiceApp {
    pub(super) fn start_key_capture(&mut self, target: CaptureTarget) {
        if self.jobs.job != BackgroundJob::Idle {
            return;
        }
        self.reset_hotkey();
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        self.set_job(BackgroundJob::Capture);
        self.jobs.capture_target = target;
        self.jobs.capture_rx = Some(receiver);
        self.status = "请按下新的按键…".to_string();
        std::thread::spawn(move || {
            let result = local_voice::hotkey::capture_key(std::time::Duration::from_secs(10))
                .map(|spec| spec.label().to_string())
                .map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    pub(super) fn can_replace_last(&self) -> bool {
        if self.runtime.last_typed.is_empty() {
            return false;
        }
        if !insert::target_still_focused(self.typing.type_focus, self.typing.type_control) {
            return false;
        }
        if local_voice::hotkey::take_user_activity() {
            return false;
        }
        let Some(hwnd) = self.runtime.last_field else {
            return false;
        };
        local_voice::field::text_still_contains(hwnd, &self.runtime.last_typed)
    }

    pub(super) fn cancel_dictation(&mut self) {
        let tailing = self.status.contains("补录尾音");
        if !self.runtime.recording && !tailing && !self.runtime.discard_result {
            return;
        }
        log_line(&self.home, "cancel capture");
        self.runtime.discard_result = true;
        self.bump_type_generation();
        let cancelled = self
            .runtime
            .session
            .as_ref()
            .map(|session| session.cancel())
            .unwrap_or(true);
        if !cancelled {
            self.status = "识别会话已退出，已取消这次听写".to_string();
        }
        self.runtime.recording = false;
        self.runtime.show_indicator = false;
        self.runtime.redo_mode = false;
        self.runtime.snippet_mode = false;
        self.typing.live_draft.reset();
        self.runtime.partial.clear();
        if self.runtime.mic_source
            && self.settings.typing.type_at_cursor
            && self.typing.live_type_ok
        {
            self.enqueue_type(TypeCmd::Live(String::new()));
            self.enqueue_type(TypeCmd::Reset);
        }
        if self.runtime.stop_notice.allow("已取消这次听写", true) {
            self.status = "已取消这次听写".to_string();
        }
    }

    pub(super) fn switch_trigger_mode(&mut self) {
        if self.runtime.recording || self.status.contains("补录尾音") {
            self.status = "听写进行中，先结束再切换录音方式".to_string();
            return;
        }
        self.settings.keys.trigger_mode = if self.settings.keys.trigger_mode == "toggle" {
            "hold".to_string()
        } else {
            "toggle".to_string()
        };
        self.mark_settings_dirty();
        self.status = if self.settings.keys.trigger_mode == "toggle" {
            "已改为按一下开关".to_string()
        } else {
            "已改为按住说话".to_string()
        };
    }

    pub(super) fn set_paused(&mut self, paused: bool) {
        if self.runtime.paused == paused {
            return;
        }
        self.runtime.paused = paused;
        if paused {
            if self.runtime.recording {
                self.release();
            }
            self.reset_hotkey();
            self.status = "听写已暂停".to_string();
        } else {
            self.status = "听写已恢复".to_string();
        }
    }
}
