use std::sync::mpsc;

use local_voice::models::Store;

use super::{BackgroundJob, VoiceApp};

impl VoiceApp {
    pub(super) fn download_models(&mut self) {
        if self.jobs.job != BackgroundJob::Idle {
            return;
        }
        let store = Store::with_models_dir(
            self.home.clone(),
            self.jobs.store.models_dir().to_path_buf(),
        );
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let sender2 = sender.clone();
        self.set_job(BackgroundJob::Download);
        self.jobs.download_rx = Some(receiver);
        self.status = "正在从 HuggingFace 下载…".to_string();

        let need_speaker = self.settings.engine.use_voiceprint;
        let streaming = self.settings.streaming();
        std::thread::spawn(move || {
            let result = store.download_hf(|file, done, total| {
                let message = if total > 0 {
                    let percent = done as f64 * 100.0 / total as f64;
                    format!(
                        "下载 {file} {percent:.0}%（{:.1}/{:.1} MB）",
                        done as f64 / 1_048_576.0,
                        total as f64 / 1_048_576.0
                    )
                } else {
                    format!("下载 {file} {:.1} MB", done as f64 / 1_048_576.0)
                };
                let _ = sender2.send(message);
                if let Some(waker) = &waker {
                    waker.wake();
                }
            });

            match result {
                Ok(_) => {
                    let failed: Vec<String> = store
                        .statuses()
                        .into_iter()
                        .filter(|(asset, installed)| {
                            !installed
                                && Store::required_for_dictation(need_speaker, streaming)
                                    .any(|required| required.file == asset.file)
                        })
                        .map(|(asset, _)| asset.file.to_string())
                        .collect();
                    if failed.is_empty() {
                        let _ = sender.send("done".to_string());
                    } else {
                        let _ = sender.send(format!(
                            "error: 模型不完整或校验失败：{}",
                            failed.join("，")
                        ));
                    }
                }
                Err(error) => {
                    let _ = sender.send(format!("error: {error:#}"));
                }
            }
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }
}
