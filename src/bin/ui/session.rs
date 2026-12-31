// ---- session ----
use super::*;

use local_voice::mic::Session;
use std::sync::Arc;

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

// ---- session_config ----
use std::sync::RwLock;

impl VoiceApp {
    pub(super) fn session_config(&self) -> local_voice::mic::SessionConfig {
        local_voice::mic::SessionConfig {
            home: self.home.clone(),
            models_dir: self.jobs.store.models_dir().to_path_buf(),
            lib_dir: self.jobs.lib_dir.clone(),
            device: self.settings.device_name(),
            language: self.settings.language_hint(),
            threads: self.settings.engine.threads.max(1),
            voiceprint: self.settings.voiceprint(),
            strictness: self.settings.gate_thresholds(),
            dictionary: Arc::new(RwLock::new(self.dictionary.clone())),
            use_vad: self.settings.engine.use_vad,
            live_preview: self.settings.engine.live_preview,
            polish: self.polish_options(),
            auto_stop_silence_ms: if self.settings.keys.long_dictation {
                0
            } else if self.settings.keys.trigger_mode == "toggle" {
                self.settings.keys.toggle_silence_ms
            } else {
                0
            },
            context_terms: Arc::new(RwLock::new(Vec::new())),
            hotword_score: self.settings.hotword_score(),
            preroll_ms: self.settings.keys.preroll_ms,
            short_hold_ms: self.settings.keys.short_hold_ms,
            tail_grace_ms: self.settings.keys.tail_grace_ms,
            streaming: self.settings.streaming_needed(),
            long_dictation: self.settings.keys.long_dictation,
            pause_precompute: self.settings.polish.pause_precompute,
            clean_sound: self.settings.engine.sound_clean,
            asr_model: self.settings.engine.asr_model.clone(),
            disabled_asr_models: self.settings.models.disabled_models.clone(),
        }
    }
}

// ---- session_idle ----
use std::time::Duration;

impl VoiceApp {
    pub(super) fn maybe_idle_unload(&mut self) {
        let seconds = self.settings.engine.idle_unload_seconds;
        if seconds == 0
            || self.runtime.recording
            || self.downloading()
            || self.importing()
            || self.enrolling()
            || self.jobs.recorder.is_some()
            || !self.runtime.ready
        {
            return;
        }
        if self.runtime.last_activity.elapsed() < Duration::from_secs(seconds as u64) {
            return;
        }
        let unloaded = self
            .runtime
            .session
            .as_ref()
            .map(|session| session.unload())
            .unwrap_or(true);
        if !unloaded {
            self.status = "识别会话已退出，模型未能卸载".to_string();
            return;
        }
        self.runtime.ready = false;
        self.status = "空闲，模型已卸载".to_string();
    }
}

// ---- runtime ----
use std::sync::mpsc;

use local_voice::insert;

impl VoiceApp {
    pub(super) fn start_key_capture(&mut self, target: CaptureTarget) {
        if self.jobs.job != BackgroundJob::Idle {
            return;
        }
        self.reset_hotkey();
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        self.set_job(BackgroundJob::Capture);
        self.jobs.capture_target = target;
        self.jobs.capture_rx = Some(receiver);
        self.status = "请按下新的按键…".to_string();
        std::thread::spawn(move || {
            let result = local_voice::hotkey::capture_key(std::time::Duration::from_secs(10))
                .map(|spec| spec.label().to_string())
                .map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    pub(super) fn can_replace_last(&self) -> bool {
        if self.runtime.last_typed.is_empty() {
            return false;
        }
        if !insert::target_still_focused(self.typing.type_focus, self.typing.type_control) {
            return false;
        }
        if local_voice::hotkey::take_user_activity() {
            return false;
        }
        let Some(hwnd) = self.runtime.last_field else {
            return false;
        };
        local_voice::field::text_still_contains(hwnd, &self.runtime.last_typed)
    }

    pub(super) fn cancel_dictation(&mut self) {
        let tailing = self.status.contains("补录尾音");
        if !self.runtime.recording && !tailing && !self.runtime.discard_result {
            return;
        }
        log_line(&self.home, "cancel capture");
        self.runtime.discard_result = true;
        self.bump_type_generation();
        let cancelled = self
            .runtime
            .session
            .as_ref()
            .map(|session| session.cancel())
            .unwrap_or(true);
        if !cancelled {
            self.status = "识别会话已退出，已取消这次听写".to_string();
        }
        self.runtime.recording = false;
        self.runtime.show_indicator = false;
        self.runtime.redo_mode = false;
        self.runtime.snippet_mode = false;
        self.typing.live_draft.reset();
        self.runtime.partial.clear();
        if self.runtime.mic_source
            && self.settings.typing.type_at_cursor
            && self.typing.live_type_ok
        {
            self.enqueue_type(TypeCmd::Live(String::new()));
            self.enqueue_type(TypeCmd::Reset);
        }
        if self.runtime.stop_notice.allow("已取消这次听写", true) {
            self.status = "已取消这次听写".to_string();
        }
    }

    pub(super) fn switch_trigger_mode(&mut self) {
        if self.runtime.recording || self.status.contains("补录尾音") {
            self.status = "听写进行中，先结束再切换录音方式".to_string();
            return;
        }
        self.settings.keys.trigger_mode = if self.settings.keys.trigger_mode == "toggle" {
            "hold".to_string()
        } else {
            "toggle".to_string()
        };
        self.mark_settings_dirty();
        self.status = if self.settings.keys.trigger_mode == "toggle" {
            "已改为按一下开关".to_string()
        } else {
            "已改为按住说话".to_string()
        };
    }

    pub(super) fn set_paused(&mut self, paused: bool) {
        if self.runtime.paused == paused {
            return;
        }
        self.runtime.paused = paused;
        if paused {
            if self.runtime.recording {
                self.release();
            }
            self.reset_hotkey();
            self.status = "听写已暂停".to_string();
        } else {
            self.status = "听写已恢复".to_string();
        }
    }
}

// ---- heartbeat ----

impl VoiceApp {
    pub(super) fn ensure_heartbeat(&mut self) {
        if self.runtime.heartbeat {
            return;
        }
        let Some(waker) = self.waker.clone() else {
            return;
        };
        self.runtime.heartbeat = true;
        let pace = Arc::clone(&self.runtime.heartbeat_ms);
        std::thread::spawn(move || loop {
            let ms = pace.load(std::sync::atomic::Ordering::Relaxed).max(200);
            std::thread::sleep(Duration::from_millis(ms));
            waker.wake();
        });
    }

    pub(super) fn refresh_heartbeat_pace(&self) {
        let busy = self.runtime.recording
            || self.runtime.field_watch.is_some()
            || self.runtime.watch_arm.is_some()
            || self.learn.correction.is_some()
            || self.runtime.corrected_dirty
            || self.jobs.recorder.is_some()
            || self.jobs.job != BackgroundJob::Idle
            || self.runtime.hotkey_retry_at.is_some()
            || self.typing.live_draft.pending();
        let ms = if busy { 400 } else { 2_000 };
        self.runtime
            .heartbeat_ms
            .store(ms, std::sync::atomic::Ordering::Relaxed);
    }

    pub(super) fn schedule_indicator_pulse(&self) {
        let waker = self.waker.clone();
        let pulse = Arc::clone(&self.runtime.indicator_pulse);
        let generation = pulse.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        std::thread::spawn(move || loop {
            if pulse.load(std::sync::atomic::Ordering::Relaxed) != generation {
                return;
            }
            std::thread::sleep(Duration::from_millis(120));
            if pulse.load(std::sync::atomic::Ordering::Relaxed) != generation {
                return;
            }
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    pub(super) fn stop_indicator_pulse(&self) {
        self.runtime
            .indicator_pulse
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub(super) fn schedule_field_watch(&self) {
        let waker = self.waker.clone();
        let pulse = Arc::clone(&self.runtime.field_watch_pulse);
        let generation = pulse.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        std::thread::spawn(move || loop {
            if pulse.load(std::sync::atomic::Ordering::Relaxed) != generation {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
            if pulse.load(std::sync::atomic::Ordering::Relaxed) != generation {
                return;
            }
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    pub(super) fn stop_field_watch_pulse(&self) {
        self.runtime
            .field_watch_pulse
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

// ---- poll ----
use std::time::Instant;

impl VoiceApp {
    pub(super) fn poll_uipi(&mut self) {
        if self.runtime.uipi_checked_at.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.runtime.uipi_checked_at = Instant::now();
        if !insert::is_elevated() && insert::foreground_blocks_typing() {
            if !self.runtime.uipi_warned {
                self.status =
                    "目标窗口以管理员身份运行，请在托盘菜单选择「以管理员身份重启」".to_string();
                self.runtime.uipi_warned = true;
            }
        } else {
            self.runtime.uipi_warned = false;
        }
    }

    pub(super) fn poll_user_activity(&mut self) {
        if !local_voice::hotkey::take_user_activity() {
            return;
        }
        if self.typing.live_type_ok && (self.runtime.recording || !self.runtime.partial.is_empty())
        {
            self.typing.live_type_ok = false;
            self.typing.live_draft.reset();
            self.status = "检测到键盘或鼠标操作，停止改写已上屏的草稿".to_string();
        }
    }

    pub(super) fn flush_stable_draft(&mut self) {
        if !(self.runtime.mic_source
            && self.settings.typing.type_at_cursor
            && self.typing.live_type_ok)
        {
            return;
        }
        if let Some(text) = self.typing.live_draft.flush(Instant::now()) {
            self.type_live(&text);
        } else if self.typing.live_draft.pending() {
            self.schedule_stable_flush();
        }
    }

    pub(super) fn schedule_stable_flush(&self) {
        if self
            .runtime
            .stable_flush_armed
            .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return;
        }
        let waker = self.waker.clone();
        let armed = Arc::clone(&self.runtime.stable_flush_armed);
        std::thread::spawn(move || {
            std::thread::sleep(local_voice::stability::STABLE_AFTER);
            armed.store(false, std::sync::atomic::Ordering::SeqCst);
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    pub(super) fn poll_timeout_diag(&mut self) {
        if let Some(line) = local_voice::field::take_timeout_diag() {
            log_line(&self.home, &line);
        }
    }

    pub(super) fn poll_desktop(&mut self) {
        if self.runtime.recording && !local_voice::field::input_desktop_available() {
            self.cancel_dictation();
            self.status = "桌面已切换，已结束这次听写".to_string();
        }
    }

    pub(super) fn poll_recent_scope(&mut self) {
        if self.runtime.recent_said.is_empty() {
            return;
        }
        if self.runtime.recent_scope_checked_at.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.runtime.recent_scope_checked_at = Instant::now();
        let app = local_voice::field::foreground_app();
        if !self.learning_allowed(&app) {
            self.runtime.recent_said.clear();
        }
    }
}

// ---- files ----

use local_voice::config::settings_path;
use local_voice::dictionary::Dictionary;
use local_voice::models::Store;

impl VoiceApp {
    pub(super) fn refresh_file_stamps(&mut self) {
        self.settings_stamp = file_stamp(&settings_path(&self.home));
        self.dictionary_stamp = file_stamp(&Dictionary::path_in(&self.home));
        self.snippets_stamp = file_stamp(&local_voice::snippets::SnippetBook::path_in(&self.home));
        self.literals_stamp = file_stamp(&local_voice::literal::LiteralBook::path_in(&self.home));
    }

    pub(super) fn polish_options(&self) -> local_voice::rewrite::PolishOptions {
        let mut options = local_voice::rewrite::PolishOptions::from_settings(&self.settings);
        options.literals = self.learn.literals.pairs();
        options
    }

    pub(super) fn stop_live_capture(&mut self) {
        if self.runtime.recording {
            self.release();
        }
        if let Some(mut recorder) = self.jobs.recorder.take() {
            let _ = recorder.stop();
        }
        self.jobs.enroll_slot = None;
    }

    pub(super) fn auto_save(&mut self) {
        if self.saved {
            return;
        }
        self.settings.clamp();
        match self.settings.save(&settings_path(&self.home)) {
            Ok(()) => {
                self.saved = true;
                self.settings_stamp = file_stamp(&settings_path(&self.home));
                self.apply_runtime_settings();
            }
            Err(error) => {
                self.status = format!("设置保存失败：{error}");
            }
        }
    }

    pub(super) fn apply_runtime_settings(&mut self) {
        if self.runtime.recording
            || self.jobs.recorder.is_some()
            || self.verifying()
            || self.downloading()
            || self.importing()
            || self.enrolling()
        {
            return;
        }
        let models = self.settings.models_path(&self.home);
        if models != self.jobs.store.models_dir() {
            self.jobs.store = Store::with_models_dir(self.home.clone(), models);
            self.refresh_models();
            self.jobs.auto_verified = false;
            self.reset_session();
        }
        self.check_engine_key();
        if self.runtime.polish_dirty || !self.saved {
            let polish = self.polish_options();
            if polish != self.runtime.last_polish {
                if let Some(session) = &self.runtime.session {
                    session.set_polish(polish.clone());
                }
                self.runtime.last_polish = polish;
            }
            self.runtime.polish_dirty = false;
        }
        local_voice::hotkey::set_word_shortcuts(self.settings.learn.word_shortcuts);
        local_voice::hotkey::set_correction_shortcut(self.settings.learn.correction_shortcut);
        self.learn.temp_words.expire(Instant::now());
    }
}

// ---- files_poll ----

use local_voice::config::Settings;

impl VoiceApp {
    pub(super) fn poll_external_files(&mut self) {
        if self.runtime.recording || self.jobs.recorder.is_some() {
            return;
        }
        if self.runtime.last_file_poll.elapsed() < Duration::from_millis(2_000) {
            return;
        }
        self.runtime.last_file_poll = Instant::now();
        let settings_path = settings_path(&self.home);
        let settings_stamp = file_stamp(&settings_path);
        if self.saved && settings_stamp != self.settings_stamp {
            let (settings, problem) = Settings::load_reporting(&settings_path);
            self.settings = settings;
            self.settings.clamp();
            self.settings_stamp = settings_stamp;
            self.runtime.polish_dirty = true;
            self.reset_hotkey();
            if let Some(problem) = problem {
                self.status = problem;
            } else {
                self.status = "已重新载入设置".to_string();
            }
        }
        let dictionary_path = Dictionary::path_in(&self.home);
        let dictionary_stamp = file_stamp(&dictionary_path);
        if dictionary_stamp != self.dictionary_stamp {
            let (dictionary, problem) = Dictionary::load_reporting(&dictionary_path);
            self.dictionary = dictionary;
            self.rebuild_dictionary_rows();
            if let Some(session) = &self.runtime.session {
                session.set_dictionary(self.dictionary.clone());
            }
            self.dictionary_stamp = dictionary_stamp;
            if let Some(problem) = problem {
                self.status = problem;
            }
        }
        let snippets_path = local_voice::snippets::SnippetBook::path_in(&self.home);
        let snippets_stamp = file_stamp(&snippets_path);
        if snippets_stamp != self.snippets_stamp {
            self.learn.snippets = local_voice::snippets::SnippetBook::load(&snippets_path);
            self.snippets_stamp = snippets_stamp;
        }
        let literals_path = local_voice::literal::LiteralBook::path_in(&self.home);
        let literals_stamp = file_stamp(&literals_path);
        if literals_stamp != self.literals_stamp {
            self.learn.literals = local_voice::literal::LiteralBook::load(&literals_path);
            self.literals_stamp = literals_stamp;
            self.runtime.polish_dirty = true;
        }
    }
}
