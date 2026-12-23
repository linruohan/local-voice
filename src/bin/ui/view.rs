use std::time::Instant;

use cpui::{Color, IconName, Ui};
use local_voice::audio::TARGET_RATE;
use local_voice::dictionary::Dictionary;
use local_voice::enroll::{self, Recorder};

use super::{summarize_changes, VoiceApp, PASSAGES};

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
    pub(super) fn status_bar(&self, ui: &mut Ui<'_>) {
        ui.column().gap(4).w_fill().children(|ui| {
            ui.row().gap(10).w_fill().children(|ui| {
                ui.text(&self.status).muted();
                ui.spacer();
                let missing = self.missing_models();
                let unverified = self.unverified_models();
                if self.verifying {
                    ui.badge("正在检测模型");
                } else if unverified > 0 {
                    ui.badge(format!("{unverified} 个模型未检测"));
                } else if missing > 0 {
                    ui.badge(format!("缺 {missing} 个模型")).danger();
                }
            });
            if let Some(problem) = &self.model_problem {
                ui.text(problem).text_color(Color::hex(0xF87171));
            }
        });
    }

    pub(super) fn indicator_ui(&mut self, ui: &mut Ui<'_>) {
        ui.column()
            .fill()
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.icon(IconName::Mic)
                    .size(45)
                    .text_color(Color::hex(0x22C55E));
            });
    }

    fn device_picker(&mut self, ui: &mut Ui<'_>) {
        ui.row().gap(8).w_fill().children(|ui| {
            if ui
                .select(&mut self.settings.device, &self.device_options)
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
            ui.form().children(|ui| {
                ui.field("语言").children(|ui| {
                    if ui
                        .select(&mut self.settings.language, language_options())
                        .changed()
                    {
                        self.mark_settings_dirty();
                    }
                });
                ui.field("麦克风").children(|ui| {
                    self.device_picker(ui);
                });
                ui.field("线程数")
                    .description("SenseVoice 推理线程，最多 4 个")
                    .children(|ui| {
                        let mut threads = self.settings.threads;
                        if ui.slider(&mut threads, 1..=4).changed() {
                            self.settings.threads = threads;
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("断句")
                    .description("边说边断句，逐句出字；关闭后松开按键一次性识别整段（最长 30 秒）")
                    .children(|ui| {
                        if ui.switch(&mut self.settings.use_vad, "启用 VAD").changed() {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("实时草稿")
                    .description("按住说话时大约每 1.2 秒用最近 6 秒音频刷新草稿；关闭可降低 CPU")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.live_preview, "显示实时草稿")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("空闲卸载")
                    .description("空闲一段时间后释放模型内存；0 表示一直常驻。下次按键会重新加载")
                    .children(|ui| {
                        let mut seconds = self.settings.idle_unload_seconds as i32;
                        if ui.slider(&mut seconds, 0..=3600).changed() {
                            self.settings.idle_unload_seconds = if seconds <= 0 {
                                0
                            } else {
                                seconds.max(30) as u32
                            };
                            self.mark_settings_dirty();
                        }
                    });
            });
        });

        if !self.partial.is_empty() {
            ui.text("实时草稿").muted();
            ui.text(&self.partial);
        }
        if !self.last.is_empty() {
            ui.text("最近一次识别").muted();
            ui.text(&self.last);
        }
    }

    pub(super) fn section_hold(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("听写只由按键触发；按键全局生效，任意窗口都能用。")
                .muted();
            ui.form().children(|ui| {
                ui.field("启用").children(|ui| {
                    if ui
                        .switch(&mut self.settings.hold_to_talk, "按键触发听写")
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
                            ui.segmented(&mut self.settings.trigger_mode)
                                .children(|group| {
                                    group.item("hold".to_string(), "按住说话");
                                    group.item("toggle".to_string(), "按一下开关");
                                });
                        if changed {
                            self.mark_settings_dirty();
                            self.reset_hotkey();
                        }
                    });
                ui.field("按键").children(|ui| {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(if self.capturing {
                            "请按下新按键…".to_string()
                        } else {
                            self.hotkey_name
                                .clone()
                                .unwrap_or_else(|| self.settings.hold_key.clone())
                        });
                        ui.spacer();
                        if ui
                            .button(if self.capturing {
                                "取消"
                            } else {
                                "按下新按键"
                            })
                            .clicked()
                        {
                            if self.capturing {
                                self.capturing = false;
                                self.capture_rx = None;
                            } else {
                                self.start_key_capture();
                            }
                        }
                    });
                });
                let presets: Vec<(String, String)> = [
                    "F8",
                    "F9",
                    "F10",
                    "F11",
                    "F12",
                    "RightCtrl",
                    "RightAlt",
                    "CapsLock",
                    "Space",
                ]
                .iter()
                .map(|name| (name.to_string(), name.to_string()))
                .collect();
                ui.field("常用按键").children(|ui| {
                    let mut value = self.settings.hold_key.clone();
                    if ui.select(&mut value, &presets).changed() {
                        self.settings.hold_key = value;
                        self.mark_settings_dirty();
                        self.reset_hotkey();
                        self.status = format!("按键改为 {}", self.settings.hold_key);
                    }
                });
                ui.field("输出")
                    .description("识别完成后把文字输入到当前光标位置")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.type_at_cursor, "输入到光标位置")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
            });
            let label = self
                .hotkey_name
                .clone()
                .unwrap_or_else(|| self.settings.hold_key.clone());
            let mode = if self.settings.trigger_mode == "toggle" {
                "按一下开关"
            } else {
                "按住说话"
            };
            if self.hotkey.is_some() {
                ui.text(format!("当前按键：{label}（{mode}，已生效）"));
            } else {
                ui.text("按键尚未生效，检查按键名是否可用").muted();
            }
        });
    }

    pub(super) fn section_dictionary(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.row().w_fill().children(|ui| {
                ui.text(format!(
                    "{} 词 / {} 种错法",
                    self.dictionary.entries.len(),
                    self.dictionary.variant_count()
                ))
                .muted();
                ui.spacer();
            });
            ui.text("把「杰森」改成「JSON」这类同音错词，识别后就地替换；多种错法用逗号分隔。")
                .muted();
            ui.row().gap(16).children(|ui| {
                if ui
                    .switch(&mut self.dictionary.enabled, "启用纠偏")
                    .changed()
                {
                    self.save_dictionary();
                }
                if ui
                    .switch(&mut self.dictionary.auto_learn, "自动学习")
                    .changed()
                {
                    self.save_dictionary();
                }
            });

            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.new_term)
                    .placeholder("词条，如 JSON");
                ui.text_input(&mut self.new_variant)
                    .placeholder("常见错法，如 杰森（可留空）");
                if ui.button("添加").clicked() {
                    let term = self.new_term.trim().to_string();
                    let variant = self.new_variant.trim().to_string();
                    if term.is_empty() {
                        self.status = "先填词条".to_string();
                    } else {
                        self.dictionary.add_term(&term);
                        if !variant.is_empty() {
                            self.dictionary.add_variants(&term, &variant);
                        }
                        self.new_term.clear();
                        self.new_variant.clear();
                        self.save_dictionary();
                    }
                }
            });

            ui.separator();
            ui.text("错词纠偏：改好下面的文本，词库记住这处差别（停顿两秒后自动学习）")
                .muted();
            if ui.text_input(&mut self.corrected).w_fill().changed() {
                self.corrected_dirty = true;
                self.last_edit = Some(Instant::now());
            }
            ui.row().gap(8).children(|ui| {
                if ui.button("学习这处修改").clicked() {
                    let outcome = self.dictionary.learn_outcome(&self.last, &self.corrected);
                    if !outcome.applied.is_empty() {
                        self.status = format!("学到 {}", summarize_changes(&outcome.applied));
                        self.save_dictionary();
                        self.sync_corrected_to_last();
                    } else if !outcome.known.is_empty() {
                        self.status = format!(
                            "这处差别词库已经记过了：{}",
                            summarize_changes(&outcome.known)
                        );
                        self.sync_corrected_to_last();
                    } else {
                        self.status = "没有可以学习的新差别".to_string();
                    }
                }
                if ui.button("按词库重写").clicked() {
                    self.corrected = self.dictionary.correct(&self.last);
                    self.corrected_mirror = self.corrected.clone();
                    self.corrected_dirty = self.corrected != self.last;
                }
            });

            ui.separator();
            ui.text(format!(
                "已添加（保存在 {}）",
                Dictionary::path_in(&self.home).display()
            ))
            .muted();

            if self.dictionary_rows.is_empty() {
                ui.text("还没有词条").muted();
            } else {
                let mut remove: Option<String> = None;
                for (term, variants) in &self.dictionary_rows {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(term);
                        ui.text(variants).muted();
                        ui.spacer();
                        if ui.button("删除").small().clicked() {
                            remove = Some(term.clone());
                        }
                    });
                }
                if let Some(term) = remove {
                    self.dictionary.remove(&term);
                    self.save_dictionary();
                }
            }
        });
    }

    pub(super) fn section_voiceprint(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("请用平常的语气朗读下面 3 段文字。每段最多录音 30 秒，读完点「结束录音」。请在平时使用语音输入的地方录制，避免其他人同时说话。")
                .muted();
            if ui
                .switch(&mut self.settings.use_voiceprint, "启用声纹门控")
                .changed()
            {
                self.mark_settings_dirty();
            }
            ui.field("严格度")
                .description("宽松更容易通过，严格更不容易被其他人触发")
                .children(|ui| {
                    let changed = ui.segmented(&mut self.settings.strictness).children(|group| {
                        group.item("relaxed".to_string(), "宽松");
                        group.item("standard".to_string(), "标准");
                        group.item("strict".to_string(), "严格");
                    });
                    if changed {
                        self.mark_settings_dirty();
                    }
                });
            ui.text("录音设备与识别页共用当前麦克风设置。").muted();

            for (index, &passage) in PASSAGES.iter().enumerate() {
                ui.card().p(12).gap(6).w_fill().children(|ui| {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(format!("第 {} / 3 段", index + 1));
                        if let Some(clip) = self.clips[index].as_ref() {
                            let seconds = clip.len() as f32 / TARGET_RATE as f32;
                            ui.text(format!("已录好 {seconds:.1} 秒")).muted();
                            ui.spacer();
                            if ui
                                .button("重录")
                                .small()
                                .disabled(self.recorder.is_some() || self.enrolling)
                                .clicked()
                            {
                                self.clips[index] = None;
                            }
                        } else {
                            ui.spacer();
                            let busy = self.recorder.is_some();
                            if self.recorder.is_some() && self.enroll_slot == Some(index) {
                                if let Some(recorder) = &self.recorder {
                                    ui.text(format!("已录 {:.1} 秒", recorder.recorded_seconds()))
                                        .muted();
                                }
                                if ui.button("结束录音").primary().clicked() {
                                    self.finish_enroll_recording();
                                }
                            } else if !busy
                                && !self.recording
                                && !self.enrolling
                                && ui.button("开始朗读").clicked()
                            {
                                match Recorder::start(
                                    self.settings.device_name().as_deref(),
                                    30.0,
                                ) {
                                    Ok(recorder) => {
                                        self.recorder = Some(recorder);
                                        self.enroll_slot = Some(index);
                                        self.status = "正在录音，读完后点「结束录音」".to_string();
                                    }
                                    Err(error) => self.status = format!("无法录音：{error}"),
                                }
                            } else if busy {
                                ui.text("先完成上一段").muted();
                            } else if self.recording {
                                ui.text("先结束当前听写").muted();
                            }
                        }
                    });
                    ui.text(passage).muted();
                });
            }

            ui.row().gap(8).children(|ui| {
                let ready = self.recorded_clip_count() == 3
                    && !self.enrolling
                    && !self.recording
                    && !self.downloading
                    && !self.importing
                    && !self.verifying;
                if ui
                    .button("生成并保存声纹")
                    .primary()
                    .disabled(!ready)
                    .clicked()
                {
                    self.start_enrollment();
                }
                if ui
                    .button("清空录制")
                    .disabled(self.recorded_clip_count() == 0 && self.recorder.is_none())
                    .clicked()
                {
                    if let Some(mut recorder) = self.recorder.take() {
                        let _ = recorder.stop();
                    }
                    self.enroll_slot = None;
                    self.clips = [None, None, None];
                    self.status = "已清空录制".to_string();
                }
                if self.enrolling {
                    ui.text("正在生成…").muted();
                }
            });

            ui.field("声纹文件")
                .description("默认保存在程序数据目录，可改成任意路径")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.voiceprint_path)
                        .placeholder("voiceprint.json")
                        .changed()
                    {
                        self.mark_settings_dirty();
                    }
                });
        });
    }

    pub(super) fn section_models(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.field("模型目录")
                .description("留空用默认 %APPDATA%\\local-voice\\models")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.models_dir)
                        .placeholder("默认目录")
                        .changed()
                    {
                        self.mark_settings_dirty();
                    }
                });
            ui.text(self.store.models_dir().display().to_string())
                .muted();

            for (file, installed, present) in &self.models {
                ui.row().gap(8).w_fill().children(|ui| {
                    ui.text(*file);
                    ui.spacer();
                    if *installed {
                        ui.badge("已安装").success();
                    } else if *present {
                        ui.badge("未检测");
                    } else {
                        ui.badge("缺失").danger();
                    }
                });
            }

            if let Some(problem) = &self.model_problem {
                ui.text(problem).text_color(Color::hex(0xF87171));
            }

            ui.field("导入目录")
                .description("按 sha256 匹配，可从 Cindy 的 voice-models 目录补齐声纹模型")
                .children(|ui| {
                    ui.text_input(&mut self.import_dir)
                        .placeholder("例如 %APPDATA%\\Cindy\\voice-models");
                });
            ui.row().gap(8).children(|ui| {
                if ui
                    .button("下载缺失模型")
                    .primary()
                    .disabled(self.downloading || self.importing || self.verifying)
                    .clicked()
                {
                    self.download_models();
                }
                if ui
                    .button("从目录导入")
                    .disabled(self.downloading || self.importing || self.verifying)
                    .clicked()
                {
                    self.import_models();
                }
                if ui
                    .button("检测模型")
                    .disabled(self.downloading || self.importing || self.verifying)
                    .clicked()
                {
                    self.verify_models();
                }
                if self.downloading {
                    ui.text("下载中…").muted();
                }
                if self.importing {
                    ui.text("导入中…").muted();
                }
            });
            ui.text("下载源：HuggingFace（边下边做 sha256 校验，中断后从断点续传）。声纹模型没有同校验和镜像，需导入或单独拉取。")
                .muted();
        });
    }
}
