use local_voice::models::{asset, Role};

use super::{BackgroundJob, VoiceApp};

impl VoiceApp {
    pub(super) fn poll_download_job(&mut self) {
        if let Some(receiver) = &self.jobs.download_rx {
            let mut lines = Vec::new();
            while let Ok(line) = receiver.try_recv() {
                lines.push(line);
            }
            for line in lines {
                if line == "done" {
                    self.clear_job(BackgroundJob::Download);
                    self.jobs.download_rx = None;
                    self.jobs.download_target = None;
                    self.refresh_models();
                    self.mark_engine_stale();
                    self.jobs.model_problem = None;
                    let need_speaker = self.settings.engine.use_voiceprint;
                    let speaker_missing = !self.jobs.store.is_installed(asset(Role::Speaker));
                    self.status = if !need_speaker && speaker_missing {
                        "听写模型已就绪；声纹模型仍需导入".to_string()
                    } else {
                        "模型已就绪".to_string()
                    };
                } else if let Some(message) = line.strip_prefix("error: ") {
                    self.clear_job(BackgroundJob::Download);
                    self.jobs.download_rx = None;
                    self.jobs.download_target = None;
                    self.jobs.model_problem = Some(format!("模型下载失败：{message}"));
                    self.status = "模型下载失败".to_string();
                } else {
                    self.status = line;
                }
            }
        }
    }
}
