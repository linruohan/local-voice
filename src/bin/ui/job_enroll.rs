use super::{BackgroundJob, EnrollMsg, VoiceApp};

impl VoiceApp {
    pub(super) fn poll_enroll_job(&mut self) {
        if let Some(receiver) = &self.jobs.enroll_rx {
            let mut messages = Vec::new();
            while let Ok(message) = receiver.try_recv() {
                messages.push(message);
            }
            for message in messages {
                self.clear_job(BackgroundJob::Enroll);
                self.jobs.enroll_rx = None;
                match message {
                    EnrollMsg::Done(path, dim, clips) => {
                        self.settings.engine.voiceprint_path = path.display().to_string();
                        self.settings.engine.use_voiceprint = true;
                        self.mark_settings_dirty();
                        self.jobs.clips = [None, None, None];
                        self.status = format!("声纹已保存（{dim} 维，{clips} 段）");
                    }
                    EnrollMsg::Failed(error) => {
                        self.status = format!("声纹生成失败：{error}");
                    }
                }
            }
        }
    }
}
