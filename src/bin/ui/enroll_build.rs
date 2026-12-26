use std::path::PathBuf;
use std::sync::mpsc;

use local_voice::enroll;
use local_voice::models::{asset, Role, Store};

use super::{BackgroundJob, EnrollMsg, VoiceApp};

impl VoiceApp {
    pub(super) fn start_enrollment(&mut self) {
        if self.enrolling() {
            return;
        }
        if self.runtime.recording {
            self.status = "请先结束当前听写再生成声纹".to_string();
            return;
        }
        if self.jobs.recorder.is_some() {
            self.status = "请先结束声纹录音".to_string();
            return;
        }
        if self.jobs.job != BackgroundJob::Idle {
            self.status = "请先等当前任务完成".to_string();
            return;
        }
        let Some(clips) = self.enrollment_clips() else {
            self.status = "先录 3 段".to_string();
            return;
        };
        if !self.jobs.store.is_installed(asset(Role::Vad))
            || !self.jobs.store.is_installed(asset(Role::Speaker))
        {
            self.status = "生成声纹需要 VAD 和声纹模型".to_string();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let store = Store::with_models_dir(
            self.home.clone(),
            self.jobs.store.models_dir().to_path_buf(),
        );
        let lib_dir = self.jobs.lib_dir.clone();
        let output = PathBuf::from(self.settings.engine.voiceprint_path.trim());
        let output = if output.as_os_str().is_empty() {
            self.home.join("voiceprint.json")
        } else {
            output
        };
        self.set_job(BackgroundJob::Enroll);
        self.jobs.enroll_rx = Some(receiver);
        self.status = "正在生成声纹…".to_string();
        // Reuse a live dictation session when one is already running.
        // Otherwise load only VAD and the speaker model; enrollment does not
        // need ASR, and it must not depend on an existing voiceprint file.
        let session = self
            .runtime
            .session
            .clone()
            .filter(|session| !session.is_finished());

        std::thread::spawn(move || {
            let built = if let Some(session) = session {
                session
                    .build_voiceprint(clips)
                    .map(|voiceprint| (voiceprint.dim, voiceprint.clips, voiceprint))
            } else {
                enroll::build_voiceprint(&store, lib_dir.as_deref(), &clips).map(|result| {
                    (
                        result.voiceprint.dim,
                        result.voiceprint.clips,
                        result.voiceprint,
                    )
                })
            };
            let message = match built {
                Ok((dim, clip_count, voiceprint)) => match voiceprint.save(&output) {
                    Ok(()) => EnrollMsg::Done(output, dim, clip_count),
                    Err(error) => EnrollMsg::Failed(format!("{error:#}")),
                },
                Err(error) => EnrollMsg::Failed(format!("{error:#}")),
            };
            let _ = sender.send(message);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }
}
