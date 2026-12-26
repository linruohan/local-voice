use std::time::Instant;

use super::{log_line, VoiceApp};

impl VoiceApp {
    pub(super) fn press(&mut self) {
        log_line(&self.home, "start capture");
        self.runtime.last_activity = Instant::now();
        if self.enrolling() {
            self.status = "正在生成声纹，请稍候".to_string();
            return;
        }
        if self.jobs.recorder.is_some() {
            self.status = "请先结束声纹录音".to_string();
            return;
        }
        if self.downloading() || self.importing() {
            self.status = "请先等模型下载或导入完成".to_string();
            return;
        }
        if self.verifying() {
            self.status = "正在检测模型，请稍候".to_string();
            return;
        }
        if !self.ensure_session() {
            return;
        }
        if self.runtime.session.is_none() {
            return;
        }
        self.press_hotwords();
        let Some(session) = &self.runtime.session else {
            return;
        };
        self.runtime.field_watch = None;
        self.stop_field_watch_pulse();
        self.runtime.watch_arm = None;
        self.runtime.post_final_hint = None;
        self.runtime.post_final_until = None;
        self.runtime.discard_result = false;
        self.bump_type_generation();
        self.runtime.stop_notice.session_started();
        let started = session.press();
        if !started {
            self.runtime.recording = false;
            self.runtime.show_indicator = false;
            self.status = "识别会话已退出，请再按一次听写键".to_string();
            return;
        }
        self.press_focus();
        self.runtime.recording = true;
        self.runtime.show_indicator = self.settings.typing.recording_indicator;
        if self.typing.live_type_ok || self.runtime.redo_mode || self.runtime.snippet_mode {
            self.status = if self.runtime.redo_mode {
                "正在重说上一段…".to_string()
            } else if self.runtime.snippet_mode {
                "请说模板口令…".to_string()
            } else if self.runtime.ready {
                "正在听…".to_string()
            } else {
                "正在听，同时加载模型…".to_string()
            };
        }
    }
}
