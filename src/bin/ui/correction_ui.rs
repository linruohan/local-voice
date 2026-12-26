use std::time::Instant;

use cpui::Ui;

use super::VoiceApp;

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
