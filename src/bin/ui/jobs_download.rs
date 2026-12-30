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
}
