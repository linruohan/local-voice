use std::sync::mpsc;

use local_voice::models::Store;

use super::{BackgroundJob, VoiceApp};

impl VoiceApp {
    pub(super) fn maybe_verify_unmarked(&mut self) {
        if self.jobs.auto_verified
            || self.verifying()
            || self.downloading()
            || self.importing()
            || self.waker.is_none()
        {
            return;
        }
        self.jobs.auto_verified = true;
        if self.jobs.store.needs_verify() {
            self.verify_models();
        }
    }

    pub(super) fn verify_models(&mut self) {
        if self.verifying() {
            return;
        }
        if self.jobs.job != BackgroundJob::Idle {
            self.status = "请先等当前任务完成".to_string();
            return;
        }
        let store = self.jobs.store.clone();
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        self.set_job(BackgroundJob::Verify);
        self.jobs.verify_rx = Some(receiver);
        self.status = "正在检测模型…".to_string();
        std::thread::spawn(move || {
            let result = store.verify().map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    pub(super) fn apply_verify_result(&mut self, result: Result<Vec<(String, bool)>, String>) {
        self.clear_job(BackgroundJob::Verify);
        self.jobs.verify_rx = None;
        match result {
            Ok(results) => {
                let need_speaker = self.settings.engine.use_voiceprint;
                let streaming = self.settings.streaming_needed();
                // Judge against the final model that will actually run
                // (including the automatic fallback), not always SenseVoice.
                let effective = local_voice::models::AsrModel::effective(
                    &self.jobs.store,
                    &self.settings.engine.asr_model,
                    &self.settings.models.disabled_models,
                );
                let model = effective
                    .map(|item| item.id().to_string())
                    .unwrap_or_else(|| self.settings.engine.asr_model.clone());
                let bad: Vec<String> = results
                    .iter()
                    .filter(|(file, ok)| {
                        !ok && Store::required_for_dictation_with(need_speaker, streaming, &model)
                            .any(|asset| asset.file == file)
                    })
                    .map(|(file, _)| file.clone())
                    .collect();
                let speaker_missing = results.iter().any(|(file, ok)| {
                    !ok && file
                        == local_voice::models::asset(local_voice::models::Role::Speaker).file
                });
                if bad.is_empty() {
                    self.jobs.model_problem = None;
                    self.status = if speaker_missing {
                        "听写模型检测通过；声纹模型仍需导入".to_string()
                    } else {
                        "模型检测通过".to_string()
                    };
                } else {
                    self.jobs.model_problem =
                        Some(format!("模型不完整或校验失败：{}", bad.join("，")));
                    self.status = "模型检测失败".to_string();
                }
            }
            Err(error) => {
                self.jobs.model_problem = Some(format!("模型检测失败：{error}"));
                self.status = "模型检测失败".to_string();
            }
        }
        self.refresh_models();
    }
}
