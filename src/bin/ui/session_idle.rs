use std::time::Duration;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn maybe_idle_unload(&mut self) {
        let seconds = self.settings.engine.idle_unload_seconds;
        if seconds == 0
            || self.runtime.recording
            || self.downloading()
            || self.importing()
            || self.enrolling()
            || self.jobs.recorder.is_some()
            || !self.runtime.ready
        {
            return;
        }
        if self.runtime.last_activity.elapsed() < Duration::from_secs(seconds as u64) {
            return;
        }
        let unloaded = self
            .runtime
            .session
            .as_ref()
            .map(|session| session.unload())
            .unwrap_or(true);
        if !unloaded {
            self.status = "识别会话已退出，模型未能卸载".to_string();
            return;
        }
        self.runtime.ready = false;
        self.status = "空闲，模型已卸载".to_string();
    }
}
