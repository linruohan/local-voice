use std::time::Instant;

use cpui::{Color, Ui};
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
                ui.field("识别方式")
                    .description(
                        "流式只加载 X-ASR，边说边出字；非流式只加载 SenseVoice，松开后再识别",
                    )
                    .children(|ui| {
                        let changed = ui.segmented(&mut self.settings.asr_mode).children(|group| {
                            group.item("streaming".to_string(), "流式");
                            group.item("offline".to_string(), "非流式");
                        });
                        if changed {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("线程数")
                    .description("识别线程，最多 4 个")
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
                ui.field("数字写法")
                    .description(
                        "把「三点」「百分之七十六」收成 3、76%；算式模式还会把加减乘除收成符号",
                    )
                    .children(|ui| {
                        let options = vec![
                            ("math".to_string(), "数字和算式".to_string()),
                            ("arabic".to_string(), "只转数字".to_string()),
                            ("off".to_string(), "保持汉字".to_string()),
                        ];
                        if ui
                            .select(&mut self.settings.number_style, &options)
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("字母拼读")
                    .description(
                        "把 H T M L 收成 HTML；known 只合并常见缩写，always 合并所有拆开的字母",
                    )
                    .children(|ui| {
                        let options = vec![
                            ("known".to_string(), "常见缩写".to_string()),
                            ("always".to_string(), "全部合并".to_string()),
                            ("off".to_string(), "保持拆开".to_string()),
                        ];
                        if ui
                            .select(&mut self.settings.join_letters, &options)
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("大写拼读")
                    .description("把词典里没有的 X Y Z 也收成 XYZ")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.join_spaced_uppercase, "合并大写字母")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("额外缩写")
                    .description("逗号分隔，参与字母合并和热词，例如 XYZ, KVM")
                    .children(|ui| {
                        if ui
                            .text_input(&mut self.settings.letter_words)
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
                            self.settings.hotword_score = tenths as f32 / 10.0;
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("实时草稿")
                    .description("流式模式下边说边出草稿；关闭后仍等松开再给出最终文本")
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
                ui.field("长篇听写")
                    .description(
                        "按一次开始、再按一次结束。说话停顿时内部切段，原始音频保持完整，中途不提前定稿",
                    )
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.long_dictation, "按停顿切段")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("按键").children(|ui| {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(
                            if self.capturing && self.capture_target == super::CaptureTarget::Hold {
                                "请按下新按键…".to_string()
                            } else {
                                self.hotkey_name
                                    .clone()
                                    .unwrap_or_else(|| self.settings.hold_key.clone())
                            },
                        );
                        ui.spacer();
                        if ui
                            .button(
                                if self.capturing
                                    && self.capture_target == super::CaptureTarget::Hold
                                {
                                    "取消"
                                } else {
                                    "按下新按键"
                                },
                            )
                            .clicked()
                        {
                            if self.capturing && self.capture_target == super::CaptureTarget::Hold {
                                self.capturing = false;
                                self.capture_rx = None;
                            } else {
                                self.start_key_capture(super::CaptureTarget::Hold);
                            }
                        }
                    });
                });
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
                    let mut value = self.settings.hold_key.clone();
                    if ui.select(&mut value, &presets).changed() {
                        self.settings.hold_key = value;
                        self.mark_settings_dirty();
                        self.reset_hotkey();
                        self.status = format!("按键改为 {}", self.settings.hold_key);
                    }
                });
                ui.field("输出")
                    .description("边说边把草稿改到光标处；焦点离开后停止改写，避免误删别处文字")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.type_at_cursor, "输入到光标位置")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("纠错键")
                    .description("选中错词后按这个键，打开个人词库改字。留空则关闭")
                    .children(|ui| {
                        ui.row().gap(8).w_fill().children(|ui| {
                            if ui
                                .text_input(&mut self.settings.correct_key)
                                .placeholder("F9")
                                .changed()
                            {
                                self.mark_settings_dirty();
                                self.reset_hotkey();
                            }
                            if ui
                                .button(
                                    if self.capturing
                                        && self.capture_target == super::CaptureTarget::Correct
                                    {
                                        "取消"
                                    } else {
                                        "按下新按键"
                                    },
                                )
                                .clicked()
                            {
                                if self.capturing
                                    && self.capture_target == super::CaptureTarget::Correct
                                {
                                    self.capturing = false;
                                    self.capture_rx = None;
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
                                .text_input(&mut self.settings.snippet_key)
                                .placeholder("例如 F10")
                                .changed()
                            {
                                self.mark_settings_dirty();
                                self.reset_hotkey();
                            }
                            if ui
                                .button(
                                    if self.capturing
                                        && self.capture_target == super::CaptureTarget::Snippet
                                    {
                                        "取消"
                                    } else {
                                        "按下新按键"
                                    },
                                )
                                .clicked()
                            {
                                if self.capturing
                                    && self.capture_target == super::CaptureTarget::Snippet
                                {
                                    self.capturing = false;
                                    self.capture_rx = None;
                                } else {
                                    self.start_key_capture(super::CaptureTarget::Snippet);
                                }
                            }
                        });
                    });
                ui.field("填充词")
                    .description("定稿时去掉单独成句的「呃，」「那个，」「就是说，」")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.remove_fillers, "去掉填充词")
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
                            .switch(&mut self.settings.speech_repair, "整理明确改口")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("停顿预整理")
                    .description("说话中途安静约半秒时先整理当前草稿，再开口就丢掉。默认关闭")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.pause_precompute, "停顿时预整理")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("保守尾音")
                    .description("末字不稳时多补一段解码静音。默认关闭")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.conservative_tail, "加长解码静音")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("定稿标点")
                    .description("中文句子结尾没有标点时补上句号")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.final_punctuation, "定稿补句号")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("上下文热词")
                    .description("原生输入框里光标附近已出现的词库词，本场优先加权")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.context_hotwords, "读取附近文字")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("预卷收音")
                    .description("模型仍在时保持麦克风，按下前保留最近一段音频。0 表示说完就关麦")
                    .children(|ui| {
                        let mut millis = self.settings.preroll_ms as i32;
                        if ui.slider(&mut millis, 0..=1000).changed() {
                            self.settings.preroll_ms = if millis <= 0 {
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
                            .switch(&mut self.settings.letter_hotwords, "缩写进入热词")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("选区备用读取")
                    .description("控件读不到选区时临时复制文字，并尽量恢复原剪贴板")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.selection_clipboard, "允许临时复制")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("话筒提示")
                    .description("录音时在光标旁显示话筒，可调透明度")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.recording_indicator, "显示话筒提示")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                        let mut opacity =
                            (self.settings.recording_indicator_opacity() * 100.0) as i32;
                        if ui.slider(&mut opacity, 30..=100).changed() {
                            self.settings.recording_indicator_opacity = opacity as f32 / 100.0;
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("短句补录")
                    .description("按住短于该毫秒时，松手后再采一段尾音")
                    .children(|ui| {
                        let mut hold = self.settings.short_hold_ms as i32;
                        if ui.slider(&mut hold, 0..=3000).changed() {
                            self.settings.short_hold_ms = hold.max(0) as u32;
                            self.mark_settings_dirty();
                        }
                        let mut tail = self.settings.tail_grace_ms as i32;
                        if ui.slider(&mut tail, 200..=5000).changed() {
                            self.settings.tail_grace_ms = tail as u32;
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("开关静音停止")
                    .description("按一下开关模式下，结合人声检测，静音达到设定毫秒就自动结束。还没听到人声时至少等 3 秒。0 表示关闭")
                    .children(|ui| {
                        let mut millis = self.settings.toggle_silence_ms as i32;
                        if ui.slider(&mut millis, 0..=10000).changed() {
                            self.settings.toggle_silence_ms = if millis <= 0 {
                                0
                            } else {
                                millis.max(800) as u32
                            };
                            self.mark_settings_dirty();
                        }
                    });
            });
            let label = self
                .hotkey_name
                .clone()
                .unwrap_or_else(|| self.settings.hold_key.clone());
            let mode = if self.settings.long_dictation {
                "长篇听写"
            } else if self.settings.trigger_mode == "toggle" {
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
            ui.text("把「杰森」改成「JSON」这类同音错词。手动添加立刻生效；从修改里学习要见到两次才会替换，改回去会撤销。")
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
                if ui
                    .switch(&mut self.settings.save_eval_cases, "记下改词评测样本")
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
            ui.field("不学习的应用")
                .description("逗号分隔进程名，例如 keepass.exe。这些应用里的改字不会写入词库")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.learn_skip_apps)
                        .placeholder("keepass.exe, bitwarden.exe")
                        .w_fill()
                        .changed()
                    {
                        self.mark_settings_dirty();
                    }
                });
            ui.field("选词快捷键")
                .description("选中短词后：Ctrl+Alt+F7 记住，Ctrl+Alt+F6 仅当前应用临时使用，Ctrl+Alt+F5 撤销")
                .children(|ui| {
                    if ui
                        .switch(&mut self.settings.word_shortcuts, "启用选词快捷键")
                        .changed()
                    {
                        self.mark_settings_dirty();
                        local_voice::hotkey::set_word_shortcuts(self.settings.word_shortcuts);
                    }
                    if self.settings.word_shortcuts && self.settings.word_shortcut_conflict() {
                        ui.text("听写键、模板键或纠错键占用了 F5 到 F7，选词快捷键会抢这些键")
                            .muted();
                    }
                });
            ui.field("纠正上一句")
                .description("原生输入框整段仍对得上时，Ctrl+Alt+F8 改上一句的已知错法。需同时开启自动学习")
                .children(|ui| {
                    if ui
                        .switch(&mut self.settings.correction_shortcut, "启用纠正上一句快捷键")
                        .changed()
                    {
                        self.mark_settings_dirty();
                        local_voice::hotkey::set_correction_shortcut(
                            self.settings.correction_shortcut,
                        );
                    }
                });

            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.new_term)
                    .placeholder("词条，如 JSON");
                ui.text_input(&mut self.new_variant)
                    .placeholder("常见错法，如 杰森（可留空）");
                if ui.button("添加").clicked() {
                    let term = self.new_term.trim().to_string();
                    let variant = self.new_variant.clone();
                    if term.is_empty() {
                        self.status = "先填词条".to_string();
                    } else if self.dictionary.term(&term).is_some() && !variant.trim().is_empty() {
                        if self.dictionary.replace_variants(&term, &variant) {
                            self.save_dictionary();
                            self.status = format!("已更新 {term} 的错法");
                        }
                        self.new_term.clear();
                        self.new_variant.clear();
                    } else if !variant.trim().is_empty()
                        && self
                            .dictionary
                            .variant_owner(&variant)
                            .is_some_and(|owner| owner != term)
                    {
                        self.conflict_variant = variant;
                        self.status = format!(
                            "「{}」已属于「{}」，可移到当前词条",
                            self.conflict_variant.trim(),
                            self.dictionary
                                .variant_owner(&self.conflict_variant)
                                .unwrap_or("")
                        );
                    } else {
                        self.dictionary.add_term(&term);
                        if !variant.trim().is_empty() {
                            self.dictionary.add_variants(&term, &variant);
                        }
                        self.new_term.clear();
                        self.new_variant.clear();
                        self.conflict_variant.clear();
                        self.save_dictionary();
                    }
                }
            });
            if !self.conflict_variant.is_empty()
                && ui.button("移到这个词条").clicked() {
                    let term = self.new_term.trim().to_string();
                    if self.dictionary.move_variant(&self.conflict_variant, &term) {
                        self.new_term.clear();
                        self.new_variant.clear();
                        self.conflict_variant.clear();
                        self.save_dictionary();
                    }
                }
            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.new_alias)
                    .placeholder("候选别名，只加权不替换");
                if ui.button("添加候选").clicked() {
                    let term = self.new_term.trim().to_string();
                    let alias = self.new_alias.trim().to_string();
                    if term.is_empty() || alias.is_empty() {
                        self.status = "先填词条和候选别名".to_string();
                    } else if self.dictionary.add_alias(&term, &alias) {
                        self.new_alias.clear();
                        self.save_dictionary();
                    } else {
                        self.status = "候选别名没有加上".to_string();
                    }
                }
            });
            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.dict_path).placeholder("词库文件路径");
                let _ = ui.switch(&mut self.import_replace, "导入时替换");
                if ui.button("导出词库").clicked() {
                    match self.dictionary.save(std::path::Path::new(self.dict_path.trim())) {
                        Ok(()) => self.status = "词库已导出".to_string(),
                        Err(error) => self.status = format!("导出失败：{error:#}"),
                    }
                }
                if ui.button("导入词库").clicked() {
                    let backup = self.dictionary.clone();
                    let incoming = Dictionary::load(std::path::Path::new(self.dict_path.trim()));
                    let added = if self.import_replace {
                        self.dictionary.replace_from(&incoming)
                    } else {
                        self.dictionary.merge_from(&incoming)
                    };
                    self.save_dictionary();
                    self.import_backup = Some(backup);
                    self.status = if self.import_replace {
                        format!("已替换为 {added} 项")
                    } else {
                        format!("已合并 {added} 项")
                    };
                }
                if self.import_backup.is_some() && ui.button("撤销导入").clicked() {
                    if let Some(backup) = self.import_backup.take() {
                        self.dictionary = backup;
                        self.save_dictionary();
                        self.status = "已撤销最近一次导入".to_string();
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
            if let Some(target) = self.correction.clone() {
                ui.text(format!("选区纠错：{}", target.original)).muted();
                if !self.correction_suggestions.is_empty() {
                    ui.row().gap(8).children(|ui| {
                        for suggestion in self.correction_suggestions.clone() {
                            if ui.button(&suggestion).clicked() {
                                self.corrected = suggestion;
                                self.corrected_dirty = true;
                                self.last_edit = Some(Instant::now());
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
                                self.corrected.trim(),
                            ) {
                                Ok(()) => self.status = "已改当前选区".to_string(),
                                Err(error) => self.status = format!("{error:#}"),
                            }
                        } else {
                            self.status = "这个输入框不能安全写回，可先记住纠错，下次听写生效"
                                .to_string();
                        }
                    }
                    if ui.button("改这次并记住").clicked() {
                        let original = target.original.clone();
                        let corrected = self.corrected.trim().to_string();
                        if self.dictionary.add_variant(&corrected, &original) {
                            self.save_dictionary();
                        }
                        if target.native {
                            let _ = local_voice::field::focus_window(target.hwnd);
                            let _ = local_voice::field::replace_native_selection(
                                target.hwnd,
                                target.start,
                                target.end,
                                &corrected,
                            );
                        }
                        self.correction = None;
                        self.status = format!("已记住 {original} → {corrected}");
                    }
                });
            }

            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.trial_text)
                    .placeholder("试句，如 把这个杰森存一下");
                if ui.button("试句预览").clicked() {
                    let polished = local_voice::rewrite::polish(
                        &self.trial_text,
                        &self.dictionary,
                        &self.polish_options(),
                    );
                    self.trial_result = local_voice::rewrite::finish_sentence(
                        &polished,
                        self.settings.final_punctuation,
                    );
                    self.trial_hits = self.dictionary.correct_counted(&self.trial_text).1;
                }
            });
            if !self.trial_result.is_empty() {
                ui.text(&self.trial_result);
                ui.text(format!("词库命中 {} 处", self.trial_hits)).muted();
            }

            ui.separator();
            ui.text("文本替换").muted();
            ui.text("固定说法按原文精确替换，不进入词库学习。近音写法只出现在建议和热词里，不会自动改字。")
                .muted();
            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.new_literal_from)
                    .placeholder("原文，如 本地语音");
                ui.text_input(&mut self.new_literal_to)
                    .placeholder("换成，如 local-voice");
                if ui.button("添加替换").clicked() {
                    if self
                        .literals
                        .add(&self.new_literal_from, &self.new_literal_to)
                    {
                        self.new_literal_from.clear();
                        self.new_literal_to.clear();
                        self.save_literals();
                        self.status = "已保存文本替换".to_string();
                    } else {
                        self.status = "原文不能为空，也不能含换行".to_string();
                    }
                }
            });
            if self.literals.rules.is_empty() {
                ui.text("还没有文本替换").muted();
            } else {
                let mut remove: Option<String> = None;
                for rule in &self.literals.rules {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(&rule.from);
                        ui.text(&rule.to).muted();
                        ui.spacer();
                        if ui.button("删除").small().clicked() {
                            remove = Some(rule.from.clone());
                        }
                    });
                }
                if let Some(from) = remove {
                    self.literals.remove(&from);
                    self.save_literals();
                }
            }

            ui.row().gap(8).children(|ui| {
                if ui.button("学习这处修改").clicked() {
                    let outcome = self.dictionary.learn_outcome(&self.last, &self.corrected);
                    self.record_eval_cases(&outcome);
                    if !outcome.applied.is_empty()
                        || !outcome.pending.is_empty()
                        || !outcome.undone.is_empty()
                    {
                        self.save_dictionary();
                    }
                    if !outcome.applied.is_empty() {
                        self.status = format!("已确认并生效 {}", summarize_changes(&outcome.applied));
                        self.sync_corrected_to_last();
                    } else if !outcome.undone.is_empty() {
                        self.status = format!("已撤销 {}", summarize_changes(&outcome.undone));
                        self.sync_corrected_to_last();
                    } else if !outcome.pending.is_empty() {
                        self.status = format!(
                            "已记下候选 {}，再改一次才会生效",
                            summarize_changes(&outcome.pending)
                        );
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

            if let Some((wrong, right)) = self.post_final_hint.clone() {
                ui.separator();
                ui.text("定稿里的已知错法").muted();
                ui.text(format!("{wrong} → {right}"));
                ui.row().gap(8).children(|ui| {
                    if ui.button("改这次").clicked() {
                        if let Some(hwnd) = self.last_field {
                            if let Some(text) = local_voice::field::native_text(hwnd) {
                                if let Some(start) = text.rfind(&wrong) {
                                    let start_u = text[..start].encode_utf16().count();
                                    let end_u = start_u + wrong.encode_utf16().count();
                                    let _ = local_voice::field::focus_window(hwnd);
                                    match local_voice::field::replace_native_selection(
                                        hwnd, start_u, end_u, &right,
                                    ) {
                                        Ok(()) => {
                                            self.last_typed = self.last_typed.replacen(&wrong, &right, 1);
                                            self.post_final_hint = None;
                                            self.status = format!("已把 {wrong} 改成 {right}");
                                        }
                                        Err(error) => self.status = format!("{error:#}"),
                                    }
                                } else {
                                    self.status = "原文已改动，这次先不替换".to_string();
                                }
                            }
                        } else {
                            self.status = "当前输入框不能安全写回，可先记住".to_string();
                        }
                    }
                    if ui.button("记住").clicked() {
                        if self.dictionary.add_variant(&right, &wrong) {
                            self.save_dictionary();
                        }
                        self.post_final_hint = None;
                    }
                    if ui.button("忽略").clicked() {
                        self.post_final_hint = None;
                    }
                });
            }

            if self.dictionary_rows.is_empty() {
                ui.text("还没有词条").muted();
            } else {
                let mut remove: Option<String> = None;
                let mut edit: Option<(String, String)> = None;
                for (term, variants) in &self.dictionary_rows {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(term);
                        ui.text(variants).muted();
                        ui.spacer();
                        if ui.button("编辑").small().clicked() {
                            edit = Some((term.clone(), variants.clone()));
                        }
                        if ui.button("删除").small().clicked() {
                            remove = Some(term.clone());
                        }
                    });
                }
                if let Some((term, variants)) = edit {
                    self.new_term = term;
                    self.new_variant = if variants == "—" {
                        String::new()
                    } else {
                        variants
                            .split('，')
                            .filter(|part| !part.starts_with("候选:"))
                            .collect::<Vec<_>>()
                            .join("，")
                    };
                    self.status = "改好错法后点添加，会更新这个词条".to_string();
                }
                if let Some(term) = remove {
                    self.dictionary.remove(&term);
                    self.save_dictionary();
                }
            }

            if !self.dictionary.pending.is_empty() {
                ui.separator();
                ui.text("待确认候选").muted();
                let pending = self.dictionary.pending.clone();
                let mut confirm: Option<(String, String)> = None;
                let mut forget: Option<(String, String)> = None;
                for item in pending {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(format!("{} → {}（见过 {} 次）", item.from, item.to, item.seen));
                        ui.spacer();
                        if ui.button("确认").small().clicked() {
                            confirm = Some((item.from.clone(), item.to.clone()));
                        }
                        if ui.button("丢掉").small().clicked() {
                            forget = Some((item.from.clone(), item.to.clone()));
                        }
                    });
                }
                if let Some((from, to)) = confirm {
                    if self.dictionary.confirm_pending(&from, &to) {
                        self.save_dictionary();
                        self.status = format!("已确认 {from} → {to}");
                    }
                } else if let Some((from, to)) = forget {
                    if self.dictionary.drop_pending(&from, &to) {
                        self.save_dictionary();
                        self.status = format!("已丢掉 {from} → {to}");
                    }
                }
            }
        });
    }

    pub(super) fn section_snippets(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("只有模板键说出口令才会展开。普通听写说同一句不会插入模板。")
                .muted();
            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.new_trigger)
                    .placeholder("口令，如 插入日报模板");
                ui.text_input(&mut self.new_body)
                    .placeholder("展开后的文字");
                if ui.button("添加模板").clicked() {
                    if self.snippets.add(&self.new_trigger, &self.new_body) {
                        self.new_trigger.clear();
                        self.new_body.clear();
                        self.save_snippets();
                        self.status = "已保存模板".to_string();
                    } else {
                        self.status = "口令和正文都要填写，正文只能含换行".to_string();
                    }
                }
            });
            if self.snippets.items.is_empty() {
                ui.text("还没有模板").muted();
            } else {
                let mut remove: Option<String> = None;
                let mut edit: Option<(String, String)> = None;
                for item in &self.snippets.items {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(&item.trigger);
                        ui.text(&item.body).muted();
                        ui.spacer();
                        if ui.button("编辑").small().clicked() {
                            edit = Some((item.trigger.clone(), item.body.clone()));
                        }
                        if ui.button("删除").small().clicked() {
                            remove = Some(item.trigger.clone());
                        }
                    });
                }
                if let Some((trigger, body)) = edit {
                    self.new_trigger = trigger;
                    self.new_body = body;
                    self.status = "改好后点添加模板即可覆盖".to_string();
                }
                if let Some(trigger) = remove {
                    self.snippets.remove(&trigger);
                    self.save_snippets();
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
