use cpui::Ui;

use super::VoiceApp;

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
