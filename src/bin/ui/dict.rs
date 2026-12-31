// ---- dict ----
use super::*;

use cpui::Ui;

impl VoiceApp {
    pub(super) fn section_dictionary(&mut self, ui: &mut Ui<'_>) {
        self.dict_manage_card(ui);
        self.dict_learn_card(ui);
        self.dict_trial_card(ui);
        self.dict_literal_card(ui);
        self.dict_terms_card(ui);
    }
}

// ---- dict_edit ----

impl VoiceApp {
    pub(super) fn dict_edit_rows(&mut self, ui: &mut Ui<'_>) {
        ui.row().gap(8).w_fill().children(|ui| {
            ui.text_input(&mut self.learn.new_term)
                .placeholder("词条，如 JSON");
            ui.text_input(&mut self.learn.new_variant)
                .placeholder("常见错法，如 杰森（可留空）");
            if ui.button("添加").clicked() {
                let term = self.learn.new_term.trim().to_string();
                let variant = self.learn.new_variant.clone();
                if term.is_empty() {
                    self.status = "先填词条".to_string();
                } else if self.dictionary.term(&term).is_some() && !variant.trim().is_empty() {
                    if self.dictionary.replace_variants(&term, &variant) {
                        self.save_dictionary();
                        self.status = format!("已更新 {term} 的错法");
                    }
                    self.learn.new_term.clear();
                    self.learn.new_variant.clear();
                } else if !variant.trim().is_empty()
                    && self
                        .dictionary
                        .variant_owner(&variant)
                        .is_some_and(|owner| owner != term)
                {
                    self.learn.conflict_variant = variant;
                    self.status = format!(
                        "「{}」已属于「{}」，可移到当前词条",
                        self.learn.conflict_variant.trim(),
                        self.dictionary
                            .variant_owner(&self.learn.conflict_variant)
                            .unwrap_or("")
                    );
                } else {
                    self.dictionary.add_term(&term);
                    if !variant.trim().is_empty() {
                        self.dictionary.add_variants(&term, &variant);
                    }
                    self.learn.new_term.clear();
                    self.learn.new_variant.clear();
                    self.learn.conflict_variant.clear();
                    self.save_dictionary();
                }
            }
        });
        if !self.learn.conflict_variant.is_empty() && ui.button("移到这个词条").clicked() {
            let term = self.learn.new_term.trim().to_string();
            if self
                .dictionary
                .move_variant(&self.learn.conflict_variant, &term)
            {
                self.learn.new_term.clear();
                self.learn.new_variant.clear();
                self.learn.conflict_variant.clear();
                self.save_dictionary();
            }
        }
        ui.row().gap(8).w_fill().children(|ui| {
            ui.text_input(&mut self.learn.new_alias)
                .placeholder("候选别名，只加权不替换");
            if ui.button("添加候选").clicked() {
                let term = self.learn.new_term.trim().to_string();
                let alias = self.learn.new_alias.trim().to_string();
                if term.is_empty() || alias.is_empty() {
                    self.status = "先填词条和候选别名".to_string();
                } else if self.dictionary.add_alias(&term, &alias) {
                    self.learn.new_alias.clear();
                    self.save_dictionary();
                } else {
                    self.status = "候选别名没有加上".to_string();
                }
            }
        });
        self.dict_io_rows(ui);
    }
}

// ---- dict_io ----
use local_voice::dictionary::Dictionary;

impl VoiceApp {
    pub(super) fn dict_io_rows(&mut self, ui: &mut Ui<'_>) {
        ui.row().gap(8).w_fill().children(|ui| {
            ui.text_input(&mut self.learn.dict_path)
                .placeholder("词库文件路径");
            let _ = ui.switch(&mut self.learn.import_replace, "导入时替换");
            if ui.button("导出词库").clicked() {
                match self
                    .dictionary
                    .save(std::path::Path::new(self.learn.dict_path.trim()))
                {
                    Ok(()) => self.status = "词库已导出".to_string(),
                    Err(error) => self.status = format!("导出失败：{error:#}"),
                }
            }
            if ui.button("导入词库").clicked() {
                let backup = self.dictionary.clone();
                let incoming = Dictionary::load(std::path::Path::new(self.learn.dict_path.trim()));
                let added = if self.learn.import_replace {
                    self.dictionary.replace_from(&incoming)
                } else {
                    self.dictionary.merge_from(&incoming)
                };
                self.save_dictionary();
                self.learn.import_backup = Some(backup);
                self.status = if self.learn.import_replace {
                    format!("已替换为 {added} 项")
                } else {
                    format!("已合并 {added} 项")
                };
            }
            if self.learn.import_backup.is_some() && ui.button("撤销导入").clicked() {
                if let Some(backup) = self.learn.import_backup.take() {
                    self.dictionary = backup;
                    self.save_dictionary();
                    self.status = "已撤销最近一次导入".to_string();
                }
            }
        });
    }
}

// ---- dict_learn ----
use std::time::Instant;

impl VoiceApp {
    pub(super) fn dict_learn_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("学习与纠错").text_sm();
            ui.text("错词纠偏：改好下面的文本，词库记住这处差别（停顿两秒后自动学习）")
                .muted();
            if ui
                .text_input(&mut self.runtime.corrected)
                .w_fill()
                .changed()
            {
                self.runtime.corrected_dirty = true;
                self.learn.last_edit = Some(Instant::now());
            }
            ui.row().gap(8).children(|ui| {
                if ui.button("学习这处修改").clicked() {
                    let outcome = self
                        .dictionary
                        .learn_outcome(&self.runtime.last, &self.runtime.corrected);
                    self.record_eval_cases(&outcome);
                    if !outcome.applied.is_empty()
                        || !outcome.pending.is_empty()
                        || !outcome.undone.is_empty()
                    {
                        self.save_dictionary();
                    }
                    if !outcome.applied.is_empty() {
                        self.status =
                            format!("已确认并生效 {}", summarize_changes(&outcome.applied));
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
                    self.runtime.corrected = self.dictionary.correct(&self.runtime.last);
                    self.runtime.corrected_mirror = self.runtime.corrected.clone();
                    self.runtime.corrected_dirty = self.runtime.corrected != self.runtime.last;
                }
            });
            if let Some((wrong, right)) = self.runtime.post_final_hint.clone() {
                ui.separator();
                ui.text("定稿里的已知错法").muted();
                ui.text(format!("{wrong} → {right}"));
                ui.row().gap(8).children(|ui| {
                    if ui.button("改这次").clicked() {
                        if let Some(hwnd) = self.runtime.last_field {
                            if let Some(text) = local_voice::field::native_text(hwnd) {
                                if let Some(start) = text.rfind(&wrong) {
                                    let start_u = text[..start].encode_utf16().count();
                                    let end_u = start_u + wrong.encode_utf16().count();
                                    let _ = local_voice::field::focus_window(hwnd);
                                    match local_voice::field::replace_native_selection(
                                        hwnd, start_u, end_u, &right,
                                    ) {
                                        Ok(()) => {
                                            self.runtime.last_typed =
                                                self.runtime.last_typed.replacen(&wrong, &right, 1);
                                            self.runtime.post_final_hint = None;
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
                        self.runtime.post_final_hint = None;
                    }
                    if ui.button("忽略").clicked() {
                        self.runtime.post_final_hint = None;
                    }
                });
            }
        });
    }
}

// ---- dict_literal ----

impl VoiceApp {
    pub(super) fn dict_literal_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("文本替换").text_sm();
            ui.text("固定说法按原文精确替换，不进入词库学习。近音写法只出现在建议和热词里，不会自动改字。")
                .muted();
            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.learn.new_literal_from)
                    .placeholder("原文，如 本地语音");
                ui.text_input(&mut self.learn.new_literal_to)
                    .placeholder("换成，如 local-voice");
                if ui.button("添加替换").clicked() {
                    if self
                        .learn.literals
                        .add(&self.learn.new_literal_from, &self.learn.new_literal_to)
                    {
                        self.learn.new_literal_from.clear();
                        self.learn.new_literal_to.clear();
                        self.save_literals();
                        self.status = "已保存文本替换".to_string();
                    } else {
                        self.status = "原文不能为空，也不能含换行".to_string();
                    }
                }
            });
            if self.learn.literals.rules.is_empty() {
                ui.text("还没有文本替换").muted();
            } else {
                let mut remove: Option<String> = None;
                for rule in &self.learn.literals.rules {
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
                    self.learn.literals.remove(&from);
                    self.save_literals();
                }
            }
        });
    }
}

// ---- dict_manage ----

impl VoiceApp {
    pub(super) fn dict_manage_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("词库管理").text_sm();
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
                    .switch(&mut self.settings.learn.save_eval_cases, "记下改词评测样本")
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
            ui.field("不学习的应用")
                .description("逗号分隔进程名，例如 keepass.exe。这些应用里的改字不会写入词库")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.learn.learn_skip_apps)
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
                        .switch(&mut self.settings.learn.word_shortcuts, "启用选词快捷键")
                        .changed()
                    {
                        self.mark_settings_dirty();
                        local_voice::hotkey::set_word_shortcuts(self.settings.learn.word_shortcuts);
                    }
                    if self.settings.learn.word_shortcuts && self.settings.word_shortcut_conflict() {
                        ui.text("听写键、模板键或纠错键占用了 F5 到 F7，选词快捷键会抢这些键")
                            .muted();
                    }
                });
            ui.field("纠正上一句")
                .description("原生输入框整段仍对得上时，Ctrl+Alt+F8 改上一句的已知错法。需同时开启自动学习")
                .children(|ui| {
                    if ui
                        .switch(&mut self.settings.learn.correction_shortcut, "启用纠正上一句快捷键")
                        .changed()
                    {
                        self.mark_settings_dirty();
                        local_voice::hotkey::set_correction_shortcut(
                            self.settings.learn.correction_shortcut,
                        );
                    }
                });

            self.dict_edit_rows(ui);
        });
    }
}

// ---- dict_terms ----

impl VoiceApp {
    pub(super) fn dict_terms_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("词条").text_sm();
            ui.text(format!(
                "已添加（保存在 {}）",
                Dictionary::path_in(&self.home).display()
            ))
            .muted();

            if self.learn.dictionary_rows.is_empty() {
                ui.text("还没有词条").muted();
            } else {
                let mut remove: Option<String> = None;
                let mut edit: Option<(String, String)> = None;
                for (term, variants) in &self.learn.dictionary_rows {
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
                    self.learn.new_term = term;
                    self.learn.new_variant = if variants == "—" {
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
                        ui.text(format!(
                            "{} → {}（见过 {} 次）",
                            item.from, item.to, item.seen
                        ));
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
}

// ---- dict_trial ----

impl VoiceApp {
    pub(super) fn dict_trial_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("试句").text_sm();
            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.learn.trial_text)
                    .placeholder("试句，如 把这个杰森存一下");
                if ui.button("试句预览").clicked() {
                    let polished = local_voice::rewrite::polish(
                        &self.learn.trial_text,
                        &self.dictionary,
                        &self.polish_options(),
                    );
                    self.learn.trial_result = local_voice::rewrite::finish_sentence(
                        &polished,
                        self.settings.polish.final_punctuation,
                    );
                    self.learn.trial_hits =
                        self.dictionary.correct_counted(&self.learn.trial_text).1;
                }
            });
            if !self.learn.trial_result.is_empty() {
                ui.text(&self.learn.trial_result);
                ui.text(format!("词库命中 {} 处", self.learn.trial_hits))
                    .muted();
            }
        });
    }
}
