use std::time::Instant;

use local_voice::mic::Event;

use super::{log_line, VoiceApp};

impl VoiceApp {
    pub(super) fn poll_events(&mut self) {
        self.poll_user_activity();
        self.flush_stable_draft();
        self.poll_field_edit();
        self.poll_timeout_diag();
        self.poll_desktop();
        self.poll_recent_scope();
        let Some(receiver) = &self.runtime.receiver else {
            return;
        };
        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push(event);
        }
        for event in events {
            match event {
                Event::Ready => {
                    log_line(&self.home, "engine ready");
                    self.runtime.ready = true;
                    self.runtime.last_activity = Instant::now();
                    if self.runtime.recording {
                        self.status = "正在听…".to_string();
                    } else {
                        self.status = "就绪".to_string();
                    }
                }
                Event::Status(message) => {
                    log_line(&self.home, &format!("status: {message}"));
                    if message == "模型已卸载" {
                        self.runtime.ready = false;
                    }
                    self.status = message;
                }
                Event::Partial(text) => {
                    if self.runtime.discard_result {
                        continue;
                    }
                    // An empty partial is a clear (voiceprint rejection): it
                    // must erase the live draft even after the key was released
                    // and recording already reads false.
                    if text.is_empty() {
                        if self.runtime.mic_source
                            && self.settings.typing.type_at_cursor
                            && self.typing.live_type_ok
                            && !self.runtime.redo_mode
                            && !self.runtime.snippet_mode
                        {
                            if let Some(stable) = self.typing.live_draft.observe("", Instant::now())
                            {
                                self.type_live(&stable);
                            }
                        }
                        self.runtime.partial.clear();
                        continue;
                    }
                    if !self.runtime.recording {
                        continue;
                    }
                    if self.runtime.mic_source
                        && self.settings.typing.type_at_cursor
                        && self.typing.live_type_ok
                        && !self.runtime.redo_mode
                        && !self.runtime.snippet_mode
                    {
                        if let Some(stable) = self.typing.live_draft.observe(&text, Instant::now())
                        {
                            self.type_live(&stable);
                        } else if self.typing.live_draft.pending() {
                            self.schedule_stable_flush();
                        }
                    }
                    self.runtime.partial = text;
                }
                Event::Final(text) => self.apply_final(text),
                Event::Error(message) => {
                    log_line(&self.home, &format!("error: {message}"));
                    self.status = message;
                }
                Event::Version(version) => {
                    self.jobs.sherpa_version = Some(version);
                }
                Event::Stopped => {
                    log_line(&self.home, "capture stopped");
                    // A late Stopped from the previous turn must not hide the
                    // indicator of a capture that has already started again.
                    let still_recording = self
                        .runtime
                        .session
                        .as_ref()
                        .map(|session| session.is_recording())
                        .unwrap_or(false);
                    if still_recording {
                        continue;
                    }
                    self.runtime.recording = false;
                    self.runtime.show_indicator = false;
                    if self.runtime.discard_result {
                        self.runtime.discard_result = false;
                        if self.runtime.stop_notice.allow("已取消这次听写", true) {
                            self.status = "已取消这次听写".to_string();
                        }
                    } else if self.status.starts_with("正在听") {
                        self.status = "已停止".to_string();
                    }
                }
            }
        }
    }
}
