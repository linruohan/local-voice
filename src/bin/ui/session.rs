use local_voice::mic::Session;
use std::sync::Arc;

use super::VoiceApp;

impl VoiceApp {
    /// Rebuild the session when engine-relevant settings changed since the
    /// last check; otherwise device/language/threads changes would silently
    /// keep using the old session.
    pub(super) fn check_engine_key(&mut self) {
        if self.runtime.recording || self.jobs.recorder.is_some() {
            return;
        }
        let key = self.settings.engine_key();
        if self.runtime.engine_stale || key != self.runtime.engine_key {
            self.runtime.engine_key = key;
            self.runtime.engine_stale = false;
            self.reset_session();
        }
    }

    pub(super) fn mark_engine_stale(&mut self) {
        // Take the key from the current settings (canonical ids), never from
        // the previous loaded model, so the next reload cannot keep an old name.
        self.runtime.engine_key = self.settings.engine_key();
        if self.runtime.recording || self.jobs.recorder.is_some() {
            self.runtime.engine_stale = true;
        } else {
            self.runtime.engine_stale = false;
            self.reset_session();
        }
    }

    pub(super) fn ensure_session(&mut self) -> bool {
        if self.settings.engine.use_voiceprint {
            match self.settings.voiceprint() {
                Some(path) if path.is_file() => {}
                Some(_) => {
                    self.status = "声纹文件不存在，先生成声纹或关掉门控".to_string();
                    return false;
                }
                None => {
                    self.status = "声纹门控已打开，先生成声纹或填写声纹文件".to_string();
                    return false;
                }
            }
        }
        if let Some(session) = &self.runtime.session {
            if !session.is_finished() {
                return true;
            }
        }
        if !local_voice::abi::abi_offsets_ok() {
            self.status =
                "sherpa DLL 与程序的结构定义不匹配，请用 scripts/fetch-sherpa.ps1 重新获取"
                    .to_string();
            return false;
        }
        let effective = local_voice::models::AsrModel::effective(
            &self.jobs.store,
            &self.settings.engine.asr_model,
            &self.settings.models.disabled_models,
        );
        let Some(model) = effective else {
            self.status = "定稿模型都已关闭或文件不可用，去「模型」里启用或下载".to_string();
            return false;
        };
        if !self.jobs.store.ready_for_dictation_with(
            self.settings.engine.use_voiceprint,
            self.settings.streaming_needed(),
            model.id(),
        ) {
            self.status = self
                .jobs
                .model_problem
                .clone()
                .unwrap_or_else(|| "模型不完整，去「模型」里补齐".to_string());
            return false;
        }
        // A previous verify may have failed only because the speaker model was
        // missing. Once the gate is off and the dictation files are present,
        // that stale problem must not keep blocking the session.
        self.jobs.model_problem = None;
        let (sender, receiver) = std::sync::mpsc::channel();
        let waker = self.waker.clone();
        let config = self.session_config();
        let session = Session::start(config, false, move |event| {
            let _ = sender.send(event);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
        self.runtime.session = Some(Arc::new(session));
        self.runtime.receiver = Some(receiver);
        self.runtime.mic_source = true;
        self.runtime.ready = false;
        true
    }

    pub(super) fn reset_session(&mut self) {
        if self.runtime.recording {
            self.release();
        }
        if let Some(session) = self.runtime.session.take() {
            // Dropping a session joins the worker and may unload models; do
            // that off the UI thread so settings changes do not freeze the window.
            std::thread::spawn(move || drop(session));
        }
        self.runtime.receiver = None;
        self.runtime.ready = false;
        self.runtime.warmup_sent = false;
        self.runtime.recording = false;
        self.runtime.show_indicator = false;
        self.runtime.discard_result = false;
    }

    /// Load models in the background after the tray is up, so the first press
    /// does not wait on a cold start. Idle unload still drops them later.
    pub(super) fn maybe_warmup(&mut self) {
        if self.runtime.paused
            || self.runtime.ready
            || self.runtime.recording
            || self.runtime.warmup_sent
            || self.jobs.recorder.is_some()
            || self.downloading()
            || self.importing()
            || self.verifying()
        {
            return;
        }
        if !local_voice::abi::abi_offsets_ok() {
            return;
        }
        if self.settings.engine.use_voiceprint {
            match self.settings.voiceprint() {
                Some(path) if path.is_file() => {}
                _ => return,
            }
        }
        let effective = local_voice::models::AsrModel::effective(
            &self.jobs.store,
            &self.settings.engine.asr_model,
            &self.settings.models.disabled_models,
        );
        let Some(model) = effective else {
            return;
        };
        if !self.jobs.store.ready_for_dictation_with(
            self.settings.engine.use_voiceprint,
            self.settings.streaming_needed(),
            model.id(),
        ) {
            return;
        }
        if !self.ensure_session() {
            return;
        }
        let warmed = self
            .runtime
            .session
            .as_ref()
            .map(|session| session.warmup())
            .unwrap_or(false);
        if warmed {
            self.runtime.warmup_sent = true;
        }
    }
}
