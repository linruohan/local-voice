use std::time::Instant;

use cpui::Ui;

use super::{summarize_changes, VoiceApp};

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
