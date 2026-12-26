use std::sync::mpsc;

use local_voice::models::Store;

use super::{BackgroundJob, VoiceApp};

impl VoiceApp {
    /// Download one catalogue entry (a single ASR model, X-ASR, or VAD),
    /// mirror fallback handled in Store::download_model.
    pub(super) fn download_catalog_model(&mut self, id: &str) {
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
        self.jobs.download_target = Some(id.to_string());
        self.jobs.model_problem = None;
        self.status = format!("正在准备下载 {id}……");
        let id_owned = id.to_string();
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let result = store.download_model(&id_owned, |file, done, total| {
                let elapsed = started.elapsed().as_secs_f64().max(0.1);
                let speed = done as f64 / 1_048_576.0 / elapsed;
                let message = if total > 0 {
                    let percent = done as f64 * 100.0 / total as f64;
                    format!(
                        "下载 {file} {percent:.0}%（{:.1}/{:.1} MB，{speed:.1} MB/s）",
                        done as f64 / 1_048_576.0,
                        total as f64 / 1_048_576.0
                    )
                } else {
                    format!(
                        "下载 {file} {:.1} MB（{speed:.1} MB/s）",
                        done as f64 / 1_048_576.0
                    )
                };
                let _ = sender2.send(message);
                if let Some(waker) = &waker {
                    waker.wake();
                }
            });
            match result {
                Ok(_) => {
                    let _ = sender.send("done".to_string());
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

    #[allow(dead_code)]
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
        let asr_model = self.settings.engine.asr_model.clone();
        let disabled = self.settings.models.disabled_models.clone();
        std::thread::spawn(move || {
            let progress_sender = sender2.clone();
            let progress_waker = waker.clone();
            let result = store
                .download_hf(|file, done, total| {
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
                    let _ = progress_sender.send(message);
                    if let Some(waker) = &progress_waker {
                        waker.wake();
                    }
                })
                .and_then(|mut downloaded| {
                    let wants_qwen3 = asr_model == "qwen3-0.6b"
                        && !local_voice::models::AsrModel::disabled("qwen3-0.6b", &disabled);
                    if wants_qwen3 {
                        downloaded.extend(store.download_model("qwen3-0.6b", |_, _, _| {})?);
                    }
                    Ok(downloaded)
                });

            match result {
                Ok(_) => {
                    let effective =
                        local_voice::models::AsrModel::effective(&store, &asr_model, &disabled)
                            .map(|item| item.id().to_string())
                            .unwrap_or_else(|| asr_model.clone());
                    let failed: Vec<String> = store
                        .statuses()
                        .into_iter()
                        .filter(|(asset, installed)| {
                            !installed
                                && Store::required_for_dictation_with(
                                    need_speaker,
                                    streaming,
                                    &effective,
                                )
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
