use std::path::PathBuf;
use std::sync::mpsc;

use local_voice::models::Store;

use super::{BackgroundJob, VoiceApp};

impl VoiceApp {
    pub(super) fn downloading(&self) -> bool {
        self.jobs.job == BackgroundJob::Download
    }

    pub(super) fn importing(&self) -> bool {
        self.jobs.job == BackgroundJob::Import
    }

    pub(super) fn verifying(&self) -> bool {
        self.jobs.job == BackgroundJob::Verify
    }

    pub(super) fn enrolling(&self) -> bool {
        self.jobs.job == BackgroundJob::Enroll
    }

    pub(super) fn capturing(&self) -> bool {
        self.jobs.job == BackgroundJob::Capture
    }

    pub(super) fn cancel_key_capture(&mut self) {
        self.clear_job(BackgroundJob::Capture);
        self.jobs.capture_rx = None;
    }

    pub(super) fn set_job(&mut self, job: BackgroundJob) {
        self.jobs.job = job;
    }

    pub(super) fn clear_job(&mut self, job: BackgroundJob) {
        if self.jobs.job == job {
            self.jobs.job = BackgroundJob::Idle;
        }
    }

    pub(super) fn import_models(&mut self) {
        if self.jobs.job != BackgroundJob::Idle {
            return;
        }
        let source = PathBuf::from(self.jobs.import_dir.trim());
        if source.as_os_str().is_empty() {
            self.status = "先填写要导入的目录".to_string();
            return;
        }
        let store = Store::with_models_dir(
            self.home.clone(),
            self.jobs.store.models_dir().to_path_buf(),
        );
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        self.set_job(BackgroundJob::Import);
        self.jobs.import_rx = Some(receiver);
        self.status = "正在导入模型…".to_string();
        std::thread::spawn(move || {
            let result = store
                .import_dir(&source)
                .map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }
}
