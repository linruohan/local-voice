use super::{log_line, BackgroundJob, CaptureTarget, VoiceApp};

impl VoiceApp {
    pub(super) fn poll_background(&mut self) {
        if let Some(receiver) = &self.jobs.import_rx {
            let mut result = None;
            while let Ok(value) = receiver.try_recv() {
                result = Some(value);
            }
            if let Some(result) = result {
                self.clear_job(BackgroundJob::Import);
                self.jobs.import_rx = None;
                self.refresh_models();
                self.mark_engine_stale();
                match result {
                    Ok(imported) => {
                        self.jobs.model_problem = None;
                        self.status = if imported.is_empty() {
                            "没有导入到匹配的模型".to_string()
                        } else {
                            format!("已导入 {} 个模型", imported.len())
                        };
                    }
                    Err(error) => {
                        self.jobs.model_problem = Some(format!("模型导入失败：{error}"));
                        self.status = "模型导入失败".to_string();
                    }
                }
            }
        }

        self.poll_download_job();

        if let Some(receiver) = &self.jobs.capture_rx {
            let mut result = None;
            while let Ok(value) = receiver.try_recv() {
                result = Some(value);
            }
            if let Some(result) = result {
                self.clear_job(BackgroundJob::Capture);
                self.jobs.capture_rx = None;
                match result {
                    Ok(label) => {
                        match self.jobs.capture_target {
                            CaptureTarget::Hold => self.settings.keys.hold_key = label.clone(),
                            CaptureTarget::Correct => {
                                self.settings.keys.correct_key = label.clone()
                            }
                            CaptureTarget::Snippet => {
                                self.settings.keys.snippet_key = label.clone()
                            }
                        }
                        self.mark_settings_dirty();
                        self.reset_hotkey();
                        self.status = format!("按键改为 {label}");
                    }
                    Err(error) => {
                        self.status = format!("按键捕获失败：{error}");
                    }
                }
            }
        }

        if let Some(receiver) = &self.typing.type_rx {
            let mut results = Vec::new();
            while let Ok(result) = receiver.try_recv() {
                results.push(result);
            }
            for result in results {
                if let Err(error) = result {
                    log_line(&self.home, &format!("typing failed: {error}"));
                    self.typing.live_type_ok = false;
                    self.status = format!("无法输入到光标：{error}");
                }
            }
        }

        if let Some(receiver) = &self.jobs.verify_rx {
            let mut result = None;
            while let Ok(value) = receiver.try_recv() {
                result = Some(value);
            }
            if let Some(result) = result {
                self.apply_verify_result(result);
            }
        }

        self.poll_enroll_job();
    }
}
