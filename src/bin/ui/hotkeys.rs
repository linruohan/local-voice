use std::sync::mpsc;
use std::time::{Duration, Instant};

use local_voice::hotkey::{HoldListener, KeySpec};

use super::{log_line, VoiceApp};

impl VoiceApp {
    pub(super) fn reset_hotkey(&mut self) {
        self.runtime.hotkey = None;
        self.runtime.hotkey_events = None;
        self.runtime.hotkey_name = None;
        self.runtime.hotkey_retry_at = None;
    }

    pub(super) fn defer_hotkey_retry(&mut self) {
        self.runtime.hotkey_retry_at = Some(Instant::now() + Duration::from_secs(5));
    }

    pub(super) fn ensure_hotkey(&mut self) {
        if self.runtime.paused || !self.settings.keys.hold_to_talk {
            self.reset_hotkey();
            return;
        }
        // A registered listener stays valid until something explicitly resets
        // it; re-parsing here would leak memory every frame.
        if self.runtime.hotkey.is_some() {
            return;
        }
        if self
            .runtime
            .hotkey_retry_at
            .is_some_and(|retry_at| Instant::now() < retry_at)
        {
            return;
        }
        let spec = match KeySpec::parse(&self.settings.keys.hold_key) {
            Ok(spec) => spec,
            Err(error) => {
                self.status = format!("按键无法识别：{error}");
                self.defer_hotkey_retry();
                return;
            }
        };
        let label = spec.label().to_string();
        self.runtime.hotkey = None;
        self.runtime.hotkey_events = None;
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let correct = KeySpec::parse(&self.settings.keys.correct_key).ok();
        let snippet = KeySpec::parse(&self.settings.keys.snippet_key).ok();
        local_voice::hotkey::set_word_shortcuts(self.settings.learn.word_shortcuts);
        local_voice::hotkey::set_correction_shortcut(self.settings.learn.correction_shortcut);
        let result = HoldListener::start_watch(spec, correct, snippet, move |event| {
            let _ = sender.send(event);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
        match result {
            Ok(listener) => {
                log_line(&self.home, &format!("hotkey registered {label}"));
                self.runtime.hotkey = Some(listener);
                self.runtime.hotkey_events = Some(receiver);
                self.runtime.hotkey_name = Some(label.clone());
                self.runtime.hotkey_retry_at = None;
                self.status = format!("按住 {label} 说话");
            }
            Err(error) => {
                log_line(&self.home, &format!("hotkey failed: {error}"));
                self.status = format!("无法注册按键：{error}");
                self.runtime.hotkey_name = None;
                self.defer_hotkey_retry();
            }
        }
    }
}
