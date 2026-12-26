use cpui::Ui;

use super::VoiceApp;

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
