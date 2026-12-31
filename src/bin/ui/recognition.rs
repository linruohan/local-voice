// ---- recognition ----
use super::*;

use cpui::Ui;
use local_voice::enroll;

fn language_options() -> &'static [(String, String)] {
    static OPTIONS: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    OPTIONS.get_or_init(|| {
        [
            ("auto", "自动"),
            ("zh", "中文"),
            ("en", "英语"),
            ("ja", "日语"),
            ("ko", "韩语"),
            ("yue", "粤语"),
        ]
        .into_iter()
        .map(|(value, label)| (value.to_string(), label.to_string()))
        .collect()
    })
}

impl VoiceApp {
    fn device_picker(&mut self, ui: &mut Ui<'_>) {
        ui.row().gap(8).w_fill().children(|ui| {
            if ui
                .select(&mut self.settings.engine.device, &self.device_options)
                .changed()
            {
                self.mark_settings_dirty();
            }
            if ui.button("刷新设备").small().clicked() {
                self.devices = enroll::input_devices();
                self.rebuild_device_options();
                self.status = format!("找到 {} 个输入设备", self.devices.len());
            }
        });
    }

    pub(super) fn section_recognition(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("引擎设置").text_sm();
            ui.form().children(|ui| {
                ui.field("语言")
                    .description(
                        "识别提示语，自动=主语言（中文界面按中文提示）；说外语时选对应语言",
                    )
                    .children(|ui| {
                        if ui
                            .select(&mut self.settings.engine.language, language_options())
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("麦克风").children(|ui| {
                    self.device_picker(ui);
                });
                ui.field("识别方式")
                    .description(
                        "流式：X-ASR 边说边出草稿，SenseVoice 定稿（两个模型都加载）；非流式：只用 SenseVoice，省内存，草稿也由它预览",
                    )
                    .children(|ui| {
                        let changed =
                            ui.segmented(&mut self.settings.engine.asr_mode)
                                .children(|group| {
                                    group.item("streaming".to_string(), "流式");
                                    group.item("offline".to_string(), "非流式");
                                });
                        if changed {
                            if self.settings.engine.asr_mode == "offline" {
                                if !self
                                    .settings
                                    .models
                                    .disabled_models
                                    .iter()
                                    .any(|item| item == "x-asr")
                                {
                                    self.settings
                                        .models
                                        .disabled_models
                                        .push("x-asr".to_string());
                                }
                            } else {
                                self.settings
                                    .models
                                    .disabled_models
                                    .retain(|item| item != "x-asr");
                            }
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("定稿模型")
                    .description("SenseVoice：默认，轻快；Qwen3-ASR 0.6B：可选，准确率更高但更慢，需先在「模型」页下载约 940 MB")
                    .children(|ui| {
                        let changed = ui.segmented(&mut self.settings.engine.asr_model)
                            .children(|group| {
                                group.item("sensevoice".to_string(), "sensevoice");
                                group.item("qwen3-0.6b".to_string(), "qwen3-0.6b");
                            });
                        if changed {
                            let chosen = self.settings.engine.asr_model.clone();
                            self.settings
                                .models
                                .disabled_models
                                .retain(|id| id != &chosen);
                            self.mark_settings_dirty();
                            self.mark_engine_stale();
                            self.status = "定稿模型已切换，正在重新加载模型".to_string();
                        }
                    });
                ui.field("线程数")
                    .description("识别线程，最多 4 个")
                    .children(|ui| {
                        let mut threads = self.settings.engine.threads;
                        if ui.slider(&mut threads, 1..=4).changed() {
                            self.settings.engine.threads = threads;
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("断句")
                    .description("边说边断句，逐句出字；关闭后松开按键一次性识别整段（最长 30 秒）")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.engine.use_vad, "启用 VAD")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("声音优化")
                    .description("滤除 80 Hz 以下低频嗡声，小声说话自动提到正常音量，峰值不破音")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.engine.sound_clean, "启用声音优化")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                self.recognition_polish_fields(ui);
            });
        });

        self.recognition_preview_card(ui);
    }
}

// ---- recognition_polish ----

impl VoiceApp {
    pub(super) fn recognition_polish_fields(&mut self, ui: &mut Ui<'_>) {
        ui.field("数字写法")
            .description("把「三点」「百分之七十六」收成 3、76%；算式模式还会把加减乘除收成符号")
            .children(|ui| {
                let options = vec![
                    ("math".to_string(), "数字和算式".to_string()),
                    ("arabic".to_string(), "只转数字".to_string()),
                    ("off".to_string(), "保持汉字".to_string()),
                ];
                if ui
                    .select(&mut self.settings.polish.number_style, &options)
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("字母拼读")
            .description("把 H T M L 收成 HTML；known 只合并常见缩写，always 合并所有拆开的字母")
            .children(|ui| {
                let options = vec![
                    ("known".to_string(), "常见缩写".to_string()),
                    ("always".to_string(), "全部合并".to_string()),
                    ("off".to_string(), "保持拆开".to_string()),
                ];
                if ui
                    .select(&mut self.settings.polish.join_letters, &options)
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("大写拼读")
            .description("把词典里没有的 X Y Z 也收成 XYZ")
            .children(|ui| {
                if ui
                    .switch(
                        &mut self.settings.polish.join_spaced_uppercase,
                        "合并大写字母",
                    )
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("额外缩写")
            .description("逗号分隔，参与字母合并和热词，例如 XYZ, KVM")
            .children(|ui| {
                if ui
                    .text_input(&mut self.settings.polish.letter_words)
                    .placeholder("XYZ, KVM")
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("热词强度")
            .description("流式热词加分，常用 1.5")
            .children(|ui| {
                let mut tenths = (self.settings.hotword_score() * 10.0).round() as i32;
                if ui.slider(&mut tenths, 1..=50).changed() {
                    self.settings.engine.hotword_score = tenths as f32 / 10.0;
                    self.mark_settings_dirty();
                }
            });
        ui.field("实时草稿")
            .description("流式模式下边说边出草稿；关闭后仍等松开再给出最终文本")
            .children(|ui| {
                if ui
                    .switch(&mut self.settings.engine.live_preview, "显示实时草稿")
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("空闲卸载")
            .description("空闲一段时间后释放模型内存；0 表示一直常驻。下次按键会重新加载")
            .children(|ui| {
                let mut seconds = self.settings.engine.idle_unload_seconds as i32;
                if ui.slider(&mut seconds, 0..=3600).changed() {
                    self.settings.engine.idle_unload_seconds = if seconds <= 0 {
                        0
                    } else {
                        seconds.max(30) as u32
                    };
                    self.mark_settings_dirty();
                }
            });
    }
}

// ---- recognition_preview ----

impl VoiceApp {
    pub(super) fn recognition_preview_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("运行预览").text_sm();
            if self.runtime.partial.is_empty() && self.runtime.last.is_empty() {
                ui.text("按住听写键说话后，草稿和最近一次识别会出现在这里。")
                    .muted();
            }
            if !self.runtime.partial.is_empty() {
                ui.text("实时草稿").muted();
                ui.text(&self.runtime.partial);
            }
            if !self.runtime.last.is_empty() {
                ui.text("最近一次识别").muted();
                ui.text(&self.runtime.last);
            }
        });
    }
}

// ---- press ----
use std::time::Instant;

impl VoiceApp {
    pub(super) fn press(&mut self) {
        log_line(&self.home, "start capture");
        self.runtime.last_activity = Instant::now();
        if self.enrolling() {
            self.status = "正在生成声纹，请稍候".to_string();
            return;
        }
        if self.jobs.recorder.is_some() {
            self.status = "请先结束声纹录音".to_string();
            return;
        }
        if self.downloading() || self.importing() {
            self.status = "请先等模型下载或导入完成".to_string();
            return;
        }
        if self.verifying() {
            self.status = "正在检测模型，请稍候".to_string();
            return;
        }
        if !self.ensure_session() {
            return;
        }
        if self.runtime.session.is_none() {
            return;
        }
        self.press_hotwords();
        let Some(session) = &self.runtime.session else {
            return;
        };
        self.runtime.field_watch = None;
        self.stop_field_watch_pulse();
        self.runtime.watch_arm = None;
        self.runtime.post_final_hint = None;
        self.runtime.post_final_until = None;
        self.runtime.discard_result = false;
        self.bump_type_generation();
        self.runtime.stop_notice.session_started();
        let started = session.press();
        if !started {
            self.runtime.recording = false;
            self.runtime.show_indicator = false;
            self.status = "识别会话已退出，请再按一次听写键".to_string();
            return;
        }
        self.press_focus();
        self.runtime.recording = true;
        self.runtime.show_indicator = self.settings.typing.recording_indicator;
        if self.typing.live_type_ok || self.runtime.redo_mode || self.runtime.snippet_mode {
            self.status = if self.runtime.redo_mode {
                "正在重说上一段…".to_string()
            } else if self.runtime.snippet_mode {
                "请说模板口令…".to_string()
            } else if self.runtime.ready {
                "正在听…".to_string()
            } else {
                "正在听，同时加载模型…".to_string()
            };
        }
    }
}

// ---- press_focus ----

impl VoiceApp {
    pub(super) fn press_focus(&mut self) {
        let (window, control) = local_voice::insert::capture_target();
        self.typing.type_focus = window;
        self.typing.type_control = control;
        self.typing
            .type_target
            .0
            .store(window, std::sync::atomic::Ordering::Relaxed);
        self.typing
            .type_target
            .1
            .store(control, std::sync::atomic::Ordering::Relaxed);
        self.typing.live_draft.reset();
        let _ = local_voice::hotkey::take_user_activity();
        *self
            .typing
            .type_native
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        if window == 0 || control == 0 {
            self.typing.live_type_ok = false;
            self.status = "焦点读不到，停止上屏".to_string();
        } else if let Some(reason) = local_voice::field::write_block(control) {
            self.typing.live_type_ok = false;
            self.status = reason.to_string();
        } else if local_voice::field::is_native_control(control) {
            match local_voice::field::native_text(control) {
                Some(text) => {
                    *self
                        .typing
                        .type_native
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((control, text));
                    if self.runtime.redo_mode || self.runtime.snippet_mode {
                        self.typing.live_type_ok = false;
                    } else {
                        self.typing.live_type_ok = true;
                        self.enqueue_type(super::TypeCmd::Reset);
                    }
                }
                None => {
                    self.typing.live_type_ok = false;
                    self.status = "原文读不到，停止上屏".to_string();
                }
            }
        } else if self.runtime.redo_mode || self.runtime.snippet_mode {
            self.typing.live_type_ok = false;
        } else {
            self.typing.live_type_ok = true;
            self.enqueue_type(super::TypeCmd::Reset);
        }
    }
}

// ---- press_terms ----

impl VoiceApp {
    pub(super) fn press_hotwords(&mut self) {
        let Some(session) = &self.runtime.session else {
            return;
        };
        let mut terms = self.dictionary.hotword_terms();
        terms.extend(self.settings.letter_word_list());
        let app = local_voice::field::foreground_app();
        let mut context = self.learn.temp_words.active(&app, Instant::now());
        for term in self.recent_terms(&app) {
            if context.len() >= 8 {
                break;
            }
            if !context.iter().any(|known| known == &term) {
                context.push(term);
            }
        }
        for term in &context {
            if !terms.iter().any(|known| known == term) {
                terms.push(term.clone());
            }
        }
        if self.settings.polish.context_hotwords {
            if let Some(nearby) = local_voice::field::nearby_context() {
                for term in local_voice::field::context_terms(&nearby, &terms, 8) {
                    if context.len() >= 8 {
                        break;
                    }
                    if !context.iter().any(|known| known == &term) {
                        context.push(term);
                    }
                }
            }
        }
        if local_voice::field::code_editor_focused() {
            for term in local_voice::field::ascii_terms(&terms, 8) {
                if context.len() >= 8 {
                    break;
                }
                if !context.iter().any(|known| known == &term) {
                    context.push(term);
                }
            }
        }
        session.set_context_terms(context);
    }
}

// ---- release ----

impl VoiceApp {
    pub(super) fn press_redo(&mut self) {
        if self.runtime.last_typed.is_empty() {
            self.status = "还没有可重说的上一段".to_string();
            return;
        }
        if !local_voice::insert::target_still_focused(
            self.typing.type_focus,
            self.typing.type_control,
        ) {
            self.status = "焦点已离开，保留上一段".to_string();
            return;
        }
        let Some(hwnd) = self.runtime.last_field else {
            self.status = "当前输入框不能核对原文，保留上一段".to_string();
            return;
        };
        if !local_voice::field::text_still_contains(hwnd, &self.runtime.last_typed) {
            self.status = "原文已改动，保留上一段".to_string();
            return;
        }
        self.runtime.redo_mode = true;
        self.runtime.snippet_mode = false;
        self.press();
    }

    pub(super) fn press_snippet(&mut self) {
        self.runtime.snippet_mode = true;
        self.runtime.redo_mode = false;
        self.press();
    }

    pub(super) fn release(&mut self) {
        log_line(&self.home, "stop capture");
        self.runtime.last_activity = Instant::now();
        if !self.runtime.recording {
            self.runtime.show_indicator = false;
            return;
        }
        let released = self
            .runtime
            .session
            .as_ref()
            .map(|session| session.release())
            .unwrap_or(true);
        if !released {
            self.runtime.recording = false;
            self.runtime.show_indicator = false;
            self.status = "识别会话已退出，这次听写没有定稿".to_string();
            return;
        }
        self.runtime.recording = false;
        self.runtime.show_indicator = false;
        self.status = "已停止".to_string();
    }
}

// ---- last ----

impl VoiceApp {
    pub(super) fn correct_last_sentence(&mut self) {
        if !self.settings.learn.correction_shortcut || !self.dictionary.auto_learn {
            return;
        }
        if self.runtime.recording || self.capturing() {
            self.status = "听写或改键进行中，先结束再纠正上一句".to_string();
            return;
        }
        if self
            .runtime
            .post_final_until
            .is_none_or(|until| Instant::now() >= until)
        {
            self.runtime.post_final_hint = None;
            self.runtime.post_final_until = None;
            self.status = "上一句纠正已过期".to_string();
            return;
        }
        let Some((wrong, right)) = self.runtime.post_final_hint.clone() else {
            self.status = "上一句没有可纠正的候选".to_string();
            return;
        };
        let Some(hwnd) = self.runtime.last_field else {
            self.status = "上一句不在可核对的原生输入框里".to_string();
            return;
        };
        let Some(snapshot) = local_voice::field::snapshot_hwnd(hwnd).filter(|item| item.native)
        else {
            self.status = "原文读不到，未纠正上一句".to_string();
            return;
        };
        let expected = self
            .typing
            .type_native
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .filter(|(known, _)| *known == hwnd)
            .map(|(_, text)| text.clone());
        if expected.as_deref() != Some(snapshot.text.as_str()) {
            self.status = "原文已改动，未纠正上一句".to_string();
            return;
        }
        if snapshot.text.matches(&self.runtime.last_typed).count() != 1
            || self.runtime.last_typed.matches(&wrong).count() != 1
        {
            self.status = "上一句对不上，未纠正".to_string();
            return;
        }
        let Some(at) = snapshot.text.find(&self.runtime.last_typed) else {
            self.status = "上一句对不上，未纠正".to_string();
            return;
        };
        let Some(inner) = self.runtime.last_typed.find(&wrong) else {
            self.status = "上一句对不上，未纠正".to_string();
            return;
        };
        let start = snapshot.text[..at + inner].encode_utf16().count();
        let end = start + wrong.encode_utf16().count();
        match local_voice::field::replace_native_selection(hwnd, start, end, &right) {
            Ok(()) => {
                self.runtime.last_typed = self.runtime.last_typed.replacen(&wrong, &right, 1);
                if let Some((_, text)) = self
                    .typing
                    .type_native
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .as_mut()
                {
                    *text = snapshot.text.replacen(&wrong, &right, 1);
                }
                self.runtime.post_final_hint = None;
                self.runtime.post_final_until = None;
                self.status = format!("已把上一句的「{wrong}」改成 {right}");
            }
            Err(error) => self.status = format!("纠正上一句失败：{error}"),
        }
    }
}

// ---- finale ----

use local_voice::insert;

impl VoiceApp {
    pub(super) fn apply_final(&mut self, text: String) {
        // Release clears `recording` immediately, while Final arrives after
        // tail capture and decoder flush. Only a cancelled utterance drops it.
        if self.runtime.discard_result {
            let _ = local_voice::mic::take_last_final_repaired();
            self.typing.live_draft.reset();
            self.runtime.partial.clear();
            return;
        }
        let committed = self.typing.live_draft.commit(&text);
        let repaired = local_voice::mic::take_last_final_repaired();
        if self.runtime.snippet_mode {
            self.runtime.snippet_mode = false;
            if let Some(body) = self.learn.snippets.expand(&committed) {
                if self.runtime.mic_source && self.settings.typing.type_at_cursor {
                    self.enqueue_type(TypeCmd::Commit(body.clone()));
                }
                self.status = "已插入模板".to_string();
            } else {
                self.status = "没有匹配的模板口令".to_string();
            }
        } else if self.runtime.redo_mode {
            self.runtime.redo_mode = false;
            if self.runtime.mic_source
                && self.settings.typing.type_at_cursor
                && !committed.is_empty()
                && self.can_replace_last()
            {
                self.enqueue_type(TypeCmd::Replace {
                    previous: self.runtime.last_typed.clone(),
                    next: committed.clone(),
                });
                self.runtime.last_typed = committed.clone();
                self.status = "已用重说结果替换上一段".to_string();
            } else {
                self.status = "重说未替换，上一段仍保留".to_string();
            }
        } else if self.runtime.mic_source
            && self.settings.typing.type_at_cursor
            && !committed.is_empty()
        {
            if insert::foreground_blocks_typing() {
                log_line(&self.home, "typing blocked: target window is elevated");
                self.status =
                    "目标窗口以管理员身份运行，请在托盘菜单选择「以管理员身份重启」".to_string();
            } else if self.typing.live_type_ok
                && insert::target_still_focused(self.typing.type_focus, self.typing.type_control)
                && local_voice::field::write_block(self.typing.type_control).is_none()
                && typing::native_watch_ok(&self.typing.type_native, self.typing.type_control)
                    .is_ok()
            {
                self.enqueue_type(TypeCmd::Commit(committed.clone()));
                self.runtime.last_typed = committed.clone();
                self.runtime.last_field = local_voice::field::snapshot_focus()
                    .filter(|snapshot| snapshot.native)
                    .map(|snapshot| snapshot.hwnd);
                if let Some(hwnd) = self.runtime.last_field {
                    if !repaired {
                        self.runtime.watch_arm = Some((Instant::now(), hwnd, committed.clone()));
                        self.schedule_field_watch();
                    }
                }
                self.runtime.post_final_hint = self.dictionary.find_tail_variant(&committed);
                self.runtime.post_final_until = self
                    .runtime
                    .post_final_hint
                    .as_ref()
                    .map(|_| Instant::now() + FIELD_WATCH);
                if let Some((wrong, right)) = &self.runtime.post_final_hint {
                    self.status =
                        if self.settings.learn.correction_shortcut && self.dictionary.auto_learn {
                            format!("定稿里有「{wrong}」，可按 Ctrl+Alt+F8 改成 {right}")
                        } else {
                            format!("定稿里有「{wrong}」，可改成 {right}")
                        };
                }
            } else if self.typing.live_type_ok {
                self.typing.live_type_ok = false;
                self.status = if let Some(reason) =
                    local_voice::field::write_block(self.typing.type_control)
                {
                    reason.to_string()
                } else if let Err(reason) =
                    typing::native_watch_ok(&self.typing.type_native, self.typing.type_control)
                {
                    reason.to_string()
                } else {
                    "焦点已离开或读不到，停止上屏".to_string()
                };
            }
        } else if self.runtime.mic_source && self.settings.typing.type_at_cursor {
            self.enqueue_type(TypeCmd::Commit(String::new()));
        }
        self.record_final(&text, &committed);
        self.runtime.partial.clear();
    }
}

// ---- finale_history ----

impl VoiceApp {
    pub(super) fn record_final(&mut self, text: &str, committed: &str) {
        if !text.is_empty() {
            if self.runtime.corrected != self.runtime.corrected_mirror {
                // 用户改过但还没学习，不要把手改覆盖掉。
                self.runtime.corrected_dirty = true;
            }
            append_history(&mut self.runtime.last, text);
            if self.runtime.corrected_dirty {
                append_history(&mut self.runtime.corrected, text);
            } else {
                self.runtime.corrected = self.runtime.last.clone();
            }
            self.runtime.corrected_mirror = self.runtime.corrected.clone();
            self.learn.last_edit = Some(Instant::now());
        }
        if !committed.is_empty() && self.dictionary.touch_terms(committed) {
            self.save_dictionary();
        }
        if !committed.is_empty() {
            self.remember_recent(committed);
        }
    }
}

// ---- correct ----

use cpui::AppControl;

impl VoiceApp {
    pub(super) fn apply_word_shortcut(&mut self, action: WordAction) {
        if !self.settings.learn.word_shortcuts {
            return;
        }
        if self.runtime.recording || self.capturing() {
            self.status = "听写或改键进行中，先选词再按快捷键".to_string();
            return;
        }
        let selected = match local_voice::field::confirmed_selected_word(
            self.settings.typing.selection_clipboard,
        ) {
            Ok(term) => term,
            Err(reason) => {
                self.status = reason.to_string();
                return;
            }
        };
        let term = selected.trim();
        if !local_voice::words::is_short_word(term) {
            self.status = "请选中一个 2–32 字的短词，不要选整句或路径".to_string();
            return;
        }
        let term = term.to_string();
        let app = local_voice::field::foreground_app();
        match action {
            WordAction::Remember => {
                if self.dictionary.add_term(&term) {
                    self.save_dictionary();
                    self.status = format!("已记住 {term}，下次听写可用");
                } else {
                    self.status = format!("{term} 已在个人词库中");
                }
            }
            WordAction::Temporary => {
                self.learn.temp_words.remember(&app, &term, Instant::now());
                self.status = format!("已临时记住 {term}，当前应用 30 分钟内有效");
            }
            WordAction::Forget => {
                if self.learn.temp_words.forget(&term) {
                    self.status = format!("已去掉临时词 {term}");
                } else if self.dictionary.undo_auto_term(&term) {
                    self.save_dictionary();
                    self.status = format!("已撤销自动学到的 {term}");
                } else if self.dictionary.shortcut_removable(&term) && self.dictionary.remove(&term)
                {
                    self.save_dictionary();
                    self.status = format!("已从个人词库移除 {term}");
                } else {
                    self.status = format!("没有可撤销的 {term}");
                }
            }
        }
    }

    pub(super) fn begin_correction(&mut self, app: &mut AppControl<'_>) {
        let snapshot = local_voice::field::snapshot_focus();
        let selected = local_voice::field::selected_text_with_clipboard(
            self.settings.typing.selection_clipboard,
        );
        let Some(original) = selected.filter(|text| !text.trim().is_empty()) else {
            self.status = "先选中要纠正的词，再按纠错键".to_string();
            return;
        };
        let nearby = snapshot
            .as_ref()
            .filter(|item| item.native)
            .map(|item| item.nearby())
            .unwrap_or_default();
        self.learn.correction_suggestions = self.dictionary.suggest(&original, &nearby, 5);
        self.runtime.last = original.clone();
        self.runtime.corrected = original.clone();
        self.runtime.corrected_mirror = original.clone();
        self.runtime.corrected_dirty = false;
        self.learn.correction = snapshot.map(|snapshot| CorrectionTarget {
            hwnd: snapshot.hwnd,
            start: snapshot.sel_start,
            end: snapshot.sel_end,
            native: snapshot.native,
            original: original.clone(),
        });
        if self.learn.correction.is_none() {
            self.learn.correction = Some(CorrectionTarget {
                hwnd: 0,
                start: 0,
                end: 0,
                native: false,
                original,
            });
        }
        self.open_correction(app);
        self.status = "改好选中的词后，可只改这次或记住纠错".to_string();
    }
}

// ---- correction_ui ----

impl VoiceApp {
    pub(super) fn correction_window(&mut self, ui: &mut Ui<'_>) {
        ui.column().fill().p(16).gap(10).children(|ui| {
            self.correction_overlay(ui);
            if !self.status.is_empty() {
                ui.text(&self.status).muted().text_sm();
            }
            if self.learn.correction.is_none() && ui.button("关闭").clicked() {
                ui.close_window();
            }
        });
    }

    pub(super) fn correction_overlay(&mut self, ui: &mut Ui<'_>) {
        let Some(target) = self.learn.correction.clone() else {
            return;
        };
        ui.card().p(16).gap(10).w_fill().children(|ui| {
            ui.row().w_fill().children(|ui| {
                ui.text(format!("选区纠错：{}", target.original));
                ui.spacer();
                if ui.button("关闭").small().clicked() {
                    self.learn.correction = None;
                }
            });
            if ui
                .text_input(&mut self.runtime.corrected)
                .w_fill()
                .changed()
            {
                self.runtime.corrected_dirty = true;
                self.learn.last_edit = Some(Instant::now());
            }
            if !self.learn.correction_suggestions.is_empty() {
                ui.row().gap(8).children(|ui| {
                    for suggestion in self.learn.correction_suggestions.clone() {
                        if ui.button(&suggestion).clicked() {
                            self.runtime.corrected = suggestion;
                            self.runtime.corrected_dirty = true;
                            self.learn.last_edit = Some(Instant::now());
                        }
                    }
                });
            }
            ui.row().gap(8).children(|ui| {
                if ui.button("仅改这次").clicked() {
                    if target.native {
                        let _ = local_voice::field::focus_window(target.hwnd);
                        match local_voice::field::replace_native_selection(
                            target.hwnd,
                            target.start,
                            target.end,
                            self.runtime.corrected.trim(),
                        ) {
                            Ok(()) => self.status = "已改当前选区".to_string(),
                            Err(error) => self.status = format!("{error:#}"),
                        }
                    } else {
                        self.status =
                            "这个输入框不能安全写回，可先记住纠错，下次听写生效".to_string();
                    }
                }
                if ui.button("改这次并记住").clicked() {
                    let original = target.original.clone();
                    let corrected = self.runtime.corrected.trim().to_string();
                    if self.dictionary.add_variant(&corrected, &original) {
                        self.save_dictionary();
                    }
                    if target.native {
                        let _ = local_voice::field::focus_window(target.hwnd);
                        match local_voice::field::replace_native_selection(
                            target.hwnd,
                            target.start,
                            target.end,
                            &corrected,
                        ) {
                            Ok(()) => {
                                self.status = format!("已记住 {original} → {corrected}");
                            }
                            Err(error) => {
                                self.status = format!(
                                    "已记住 {original} → {corrected}，但写回失败：{error:#}"
                                );
                            }
                        }
                    } else {
                        self.status =
                            format!("已记住 {original} → {corrected}，这个输入框不能安全写回");
                    }
                    self.learn.correction = None;
                }
            });
        });
    }
}
