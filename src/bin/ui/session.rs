use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use local_voice::mic::Session;

use super::{log_line, VoiceApp};

impl VoiceApp {
    /// Settings that require rebuilding the engine session when they change;
    /// the dictionary is deliberately excluded because it hot-swaps.
    pub(super) fn session_signature(&self) -> String {
        let thresholds = self.settings.gate_thresholds();
        let thresholds = format!("{}/{}", thresholds.threshold, thresholds.continue_threshold);
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}",
            self.settings.device_name().unwrap_or_default(),
            self.settings.language_hint().unwrap_or_default(),
            self.settings.threads,
            self.settings.use_voiceprint,
            self.settings
                .voiceprint()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            thresholds,
            self.settings.use_vad,
            self.settings.live_preview,
        )
    }

    /// Rebuild the session when engine-relevant settings changed since the
    /// last check; otherwise device/language/threads changes would silently
    /// keep using the old session.
    pub(super) fn check_session_signature(&mut self) {
        if self.recording || self.recorder.is_some() {
            return;
        }
        let signature = self.session_signature();
        if signature != self.session_signature {
            self.session_signature = signature;
            self.reset_session();
        }
    }

    fn session_config(&self) -> local_voice::mic::SessionConfig {
        local_voice::mic::SessionConfig {
            home: self.home.clone(),
            models_dir: self.store.models_dir().to_path_buf(),
            lib_dir: self.lib_dir.clone(),
            device: self.settings.device_name(),
            language: self.settings.language_hint(),
            threads: self.settings.threads.max(1),
            voiceprint: self.settings.voiceprint(),
            strictness: self.settings.gate_thresholds(),
            dictionary: Arc::new(RwLock::new(self.dictionary.clone())),
            use_vad: self.settings.use_vad,
            live_preview: self.settings.live_preview,
        }
    }

    pub(super) fn ensure_session(&mut self) -> bool {
        if self.settings.use_voiceprint {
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
        if let Some(session) = &self.session {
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
        if !self.store.ready_for_dictation(self.settings.use_voiceprint) {
            self.status = self
                .model_problem
                .clone()
                .unwrap_or_else(|| "模型不完整，去「模型」里补齐".to_string());
            return false;
        }
        // A previous verify may have failed only because the speaker model was
        // missing. Once the gate is off and the dictation files are present,
        // that stale problem must not keep blocking the session.
        self.model_problem = None;
        let (sender, receiver) = std::sync::mpsc::channel();
        let waker = self.waker.clone();
        let config = self.session_config();
        let session = Session::start(config, false, move |event| {
            let _ = sender.send(event);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
        self.session = Some(Arc::new(session));
        self.receiver = Some(receiver);
        self.mic_source = true;
        self.ready = false;
        true
    }

    pub(super) fn reset_session(&mut self) {
        if self.recording {
            self.release();
        }
        if let Some(session) = self.session.take() {
            // Dropping a session joins the worker and may unload models; do
            // that off the UI thread so settings changes do not freeze the window.
            std::thread::spawn(move || drop(session));
        }
        self.receiver = None;
        self.ready = false;
        self.recording = false;
        self.show_indicator = false;
    }

    pub(super) fn press(&mut self) {
        log_line(&self.home, "start capture");
        self.last_activity = Instant::now();
        if self.enrolling {
            self.status = "正在生成声纹，请稍候".to_string();
            return;
        }
        if self.recorder.is_some() {
            self.status = "请先结束声纹录音".to_string();
            return;
        }
        if self.downloading || self.importing {
            self.status = "请先等模型下载或导入完成".to_string();
            return;
        }
        if self.verifying {
            self.status = "正在检测模型，请稍候".to_string();
            return;
        }
        if !self.ensure_session() {
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        session.press();
        self.recording = true;
        self.show_indicator = true;
        self.status = if self.ready {
            "正在听…".to_string()
        } else {
            "正在听，同时加载模型…".to_string()
        };
    }

    pub(super) fn release(&mut self) {
        log_line(&self.home, "stop capture");
        self.last_activity = Instant::now();
        if !self.recording {
            self.show_indicator = false;
            return;
        }
        if let Some(session) = &self.session {
            session.release();
        }
        self.recording = false;
        self.show_indicator = false;
        self.status = "已停止".to_string();
    }

    pub(super) fn maybe_idle_unload(&mut self) {
        let seconds = self.settings.idle_unload_seconds;
        if seconds == 0
            || self.recording
            || self.downloading
            || self.importing
            || self.enrolling
            || self.recorder.is_some()
            || !self.ready
        {
            return;
        }
        if self.last_activity.elapsed() < Duration::from_secs(seconds as u64) {
            return;
        }
        if let Some(session) = &self.session {
            session.unload();
        }
        self.ready = false;
        self.status = "空闲，模型已卸载".to_string();
    }
}
