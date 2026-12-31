// ---- hold ----
use super::*;

use cpui::Ui;

impl VoiceApp {
    pub(super) fn section_hold(&mut self, ui: &mut Ui<'_>) {
        self.hold_keys_card(ui);
        self.hold_dictation_card(ui);
        self.hold_typing_card(ui);
    }
}

// ---- hold_extra ----

impl VoiceApp {
    pub(super) fn hold_extra_keys(&mut self, ui: &mut Ui<'_>) {
        let presets: Vec<(String, String)> = [
            "F1",
            "F2",
            "F3",
            "F4",
            "F5",
            "F6",
            "F7",
            "F8",
            "F9",
            "F10",
            "F11",
            "F12",
            "RightCtrl",
            "RightAlt",
            "CapsLock",
            "Space",
            "Mouse4",
            "Mouse5",
        ]
        .iter()
        .map(|name| (name.to_string(), name.to_string()))
        .collect();
        ui.field("常用按键").children(|ui| {
            let mut value = self.settings.keys.hold_key.clone();
            if ui.select(&mut value, &presets).changed() {
                self.settings.keys.hold_key = value;
                self.mark_settings_dirty();
                self.reset_hotkey();
                self.status = format!("按键改为 {}", self.settings.keys.hold_key);
            }
        });
        ui.field("纠错键")
            .description("选中错词后按这个键，打开纠错小窗。留空则关闭")
            .children(|ui| {
                ui.row().gap(8).w_fill().children(|ui| {
                    if ui
                        .text_input(&mut self.settings.keys.correct_key)
                        .placeholder("F9")
                        .changed()
                    {
                        self.mark_settings_dirty();
                        self.reset_hotkey();
                    }
                    if ui
                        .button(
                            if self.capturing()
                                && self.jobs.capture_target == super::CaptureTarget::Correct
                            {
                                "取消"
                            } else {
                                "按下新按键"
                            },
                        )
                        .clicked()
                    {
                        if self.capturing()
                            && self.jobs.capture_target == super::CaptureTarget::Correct
                        {
                            self.cancel_key_capture();
                        } else {
                            self.start_key_capture(super::CaptureTarget::Correct);
                        }
                    }
                });
            });
        ui.field("模板键")
            .description("按住这个键说口令，命中后插入模板。留空则关闭")
            .children(|ui| {
                ui.row().gap(8).w_fill().children(|ui| {
                    if ui
                        .text_input(&mut self.settings.keys.snippet_key)
                        .placeholder("例如 F10")
                        .changed()
                    {
                        self.mark_settings_dirty();
                        self.reset_hotkey();
                    }
                    if ui
                        .button(
                            if self.capturing()
                                && self.jobs.capture_target == super::CaptureTarget::Snippet
                            {
                                "取消"
                            } else {
                                "按下新按键"
                            },
                        )
                        .clicked()
                    {
                        if self.capturing()
                            && self.jobs.capture_target == super::CaptureTarget::Snippet
                        {
                            self.cancel_key_capture();
                        } else {
                            self.start_key_capture(super::CaptureTarget::Snippet);
                        }
                    }
                });
            });
    }
}

// ---- hold_keys ----

impl VoiceApp {
    pub(super) fn hold_keys_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("按键").text_sm();
            ui.text("听写只由按键触发；按键全局生效，任意窗口都能用。")
                .muted();
            ui.form().children(|ui| {
                ui.field("启用").children(|ui| {
                    if ui
                        .switch(&mut self.settings.keys.hold_to_talk, "按键触发听写")
                        .changed()
                    {
                        self.mark_settings_dirty();
                        self.reset_hotkey();
                    }
                });
                ui.field("触发方式")
                    .description(
                        "按住：按下说话、松开立刻识别；按一下：按一次开始，再按一次停止并识别",
                    )
                    .children(|ui| {
                        let changed =
                            ui.segmented(&mut self.settings.keys.trigger_mode)
                                .children(|group| {
                                    group.item("hold".to_string(), "按住说话");
                                    group.item("toggle".to_string(), "按一下开关");
                                });
                        if changed {
                            self.mark_settings_dirty();
                            self.reset_hotkey();
                        }
                    });
                ui.field("长篇听写")
                    .description(
                        "按一次开始、再按一次结束。说话停顿时内部切段，原始音频保持完整，中途不提前定稿",
                    )
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.keys.long_dictation, "按停顿切段")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("按键").children(|ui| {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(
                            if self.capturing() && self.jobs.capture_target == super::CaptureTarget::Hold {
                                "请按下新按键…".to_string()
                            } else {
                                self.runtime.hotkey_name
                                    .clone()
                                    .unwrap_or_else(|| self.settings.keys.hold_key.clone())
                            },
                        );
                        ui.spacer();
                        if ui
                            .button(
                                if self.capturing()
                                    && self.jobs.capture_target == super::CaptureTarget::Hold
                                {
                                    "取消"
                                } else {
                                    "按下新按键"
                                },
                            )
                            .clicked()
                        {
                            if self.capturing() && self.jobs.capture_target == super::CaptureTarget::Hold {
                                self.cancel_key_capture();
                            } else {
                                self.start_key_capture(super::CaptureTarget::Hold);
                            }
                        }
                    });
                });
                self.hold_extra_keys(ui);
            });
            let label = self
                .runtime.hotkey_name
                .clone()
                .unwrap_or_else(|| self.settings.keys.hold_key.clone());
            let mode = if self.settings.keys.long_dictation {
                "长篇听写"
            } else if self.settings.keys.trigger_mode == "toggle" {
                "按一下开关"
            } else {
                "按住说话"
            };
            if self.runtime.hotkey.is_some() {
                ui.text(format!("当前按键：{label}（{mode}，已生效）"));
            } else {
                ui.text("按键尚未生效，检查按键名是否可用").muted();
            }
        });
    }
}

// ---- hold_talk ----

impl VoiceApp {
    pub(super) fn hold_dictation_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("听写行为").text_sm();
            ui.form().children(|ui| {
                ui.field("填充词")
                    .description("定稿时去掉单独成句的「呃，」「那个，」「就是说，」")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.polish.remove_fillers, "去掉填充词")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("改口")
                    .description(
                        "前面说错后，用后面的结论对照前面的句子，只输出最终说法。开启后整段松开再整理",
                    )
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.polish.speech_repair, "整理明确改口")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("停顿预整理")
                    .description("说话中途安静约半秒时先整理当前草稿，再开口就丢掉。默认关闭")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.polish.pause_precompute, "停顿时预整理")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("定稿标点")
                    .description("中文句子结尾没有标点时补上句号")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.polish.final_punctuation, "定稿补句号")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("上下文热词")
                    .description("原生输入框里光标附近已出现的词库词，本场优先加权")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.polish.context_hotwords, "读取附近文字")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                self.hold_timing_fields(ui);
            });
        });
    }
}

// ---- hold_timing ----

impl VoiceApp {
    pub(super) fn hold_timing_fields(&mut self, ui: &mut Ui<'_>) {
        ui.field("预卷收音")
            .description("模型仍在时保持麦克风，按下前保留最近一段音频。0 表示说完就关麦")
            .children(|ui| {
                let mut millis = self.settings.keys.preroll_ms as i32;
                if ui.slider(&mut millis, 0..=1000).changed() {
                    self.settings.keys.preroll_ms = if millis <= 0 {
                        0
                    } else {
                        millis.max(100) as u32
                    };
                    self.mark_settings_dirty();
                }
            });
        ui.field("缩写热词")
            .description("把 HTML 这类缩写直接交给流式解码")
            .children(|ui| {
                if ui
                    .switch(&mut self.settings.engine.letter_hotwords, "缩写进入热词")
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("短句补录")
            .description("按住短于该毫秒时，松手后再采一段尾音")
            .children(|ui| {
                let mut hold = self.settings.keys.short_hold_ms as i32;
                if ui.slider(&mut hold, 0..=3000).changed() {
                    self.settings.keys.short_hold_ms = hold.max(0) as u32;
                    self.mark_settings_dirty();
                }
                let mut tail = self.settings.keys.tail_grace_ms as i32;
                if ui.slider(&mut tail, 200..=5000).changed() {
                    self.settings.keys.tail_grace_ms = tail as u32;
                    self.mark_settings_dirty();
                }
            });
        ui.field("开关静音停止")
                    .description("按一下开关模式下，结合人声检测，静音达到设定毫秒就自动结束。还没听到人声时至少等 3 秒。0 表示关闭")
                    .children(|ui| {
                        let mut millis = self.settings.keys.toggle_silence_ms as i32;
                        if ui.slider(&mut millis, 0..=10000).changed() {
                            self.settings.keys.toggle_silence_ms = if millis <= 0 {
                                0
                            } else {
                                millis.max(800) as u32
                            };
                            self.mark_settings_dirty();
                        }
                    });
    }
}

// ---- hold_type ----

impl VoiceApp {
    pub(super) fn hold_typing_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("输入与提示").text_sm();
            ui.form().children(|ui| {
                ui.field("输出")
                    .description("边说边把草稿改到光标处；焦点离开后停止改写，避免误删别处文字")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.typing.type_at_cursor, "输入到光标位置")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("选区备用读取")
                    .description("控件读不到选区时临时复制文字，并尽量恢复原剪贴板")
                    .children(|ui| {
                        if ui
                            .switch(
                                &mut self.settings.typing.selection_clipboard,
                                "允许临时复制",
                            )
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("管理员权限")
                    .description("启动时请求 UAC 提权，才能把文字输入管理员窗口；默认关闭，也可从托盘右键手动提权")
                    .children(|ui| {
                        if ui
                            .switch(
                                &mut self.settings.typing.auto_elevate,
                                "启动时请求管理员权限",
                            )
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("话筒提示")
                    .description("录音时在光标旁显示话筒，可调透明度")
                    .children(|ui| {
                        if ui
                            .switch(
                                &mut self.settings.typing.recording_indicator,
                                "显示话筒提示",
                            )
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                        let mut opacity =
                            (self.settings.recording_indicator_opacity() * 100.0) as i32;
                        if ui.slider(&mut opacity, 30..=100).changed() {
                            self.settings.typing.recording_indicator_opacity =
                                opacity as f32 / 100.0;
                            self.mark_settings_dirty();
                        }
                    });
            });
        });
    }
}

// ---- hotkeys ----
use std::sync::mpsc;
use std::time::{Duration, Instant};

use local_voice::hotkey::{HoldListener, KeySpec};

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

// ---- update_hotkeys ----
use cpui::AppControl;
use local_voice::hotkey::HoldEvent;

impl VoiceApp {
    pub(super) fn poll_hotkey_events(&mut self, app: &mut AppControl<'_>) {
        if let Some(receiver) = &self.runtime.hotkey_events {
            let mut held = Vec::new();
            while let Ok(event) = receiver.try_recv() {
                held.push(event);
            }
            let toggling = self.settings.toggle_like();
            for event in held {
                match event {
                    HoldEvent::Down => {
                        if toggling {
                            let running = self
                                .runtime
                                .session
                                .as_ref()
                                .map(|session| session.is_recording())
                                .unwrap_or(false);
                            if running {
                                self.release();
                            } else {
                                self.runtime.redo_mode = false;
                                self.runtime.snippet_mode = false;
                                self.press();
                            }
                        } else {
                            self.runtime.redo_mode = false;
                            self.runtime.snippet_mode = false;
                            self.press();
                        }
                    }
                    HoldEvent::Up => {
                        if !toggling {
                            self.release();
                        }
                    }
                    HoldEvent::RedoDown => {
                        if toggling {
                            self.status = "重说请用按住说话".to_string();
                        } else {
                            self.press_redo();
                        }
                    }
                    HoldEvent::RedoUp => {
                        if !toggling {
                            self.release();
                        }
                    }
                    HoldEvent::Correct => self.begin_correction(app),
                    HoldEvent::SnippetDown => {
                        if toggling {
                            let running = self
                                .runtime
                                .session
                                .as_ref()
                                .map(|session| session.is_recording())
                                .unwrap_or(false);
                            if running {
                                self.release();
                            } else {
                                self.press_snippet();
                            }
                        } else {
                            self.press_snippet();
                        }
                    }
                    HoldEvent::SnippetUp => {
                        if !toggling {
                            self.release();
                        }
                    }
                    HoldEvent::RememberWord => self.apply_word_shortcut(WordAction::Remember),
                    HoldEvent::TempWord => self.apply_word_shortcut(WordAction::Temporary),
                    HoldEvent::ForgetWord => self.apply_word_shortcut(WordAction::Forget),
                    HoldEvent::CorrectLast => self.correct_last_sentence(),
                }
            }
        }
    }
}
