use cpui::Ui;

use super::VoiceApp;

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
