use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn section_voiceprint(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("声纹门控").text_sm();
            ui.text("请用平常的语气朗读下面 3 段文字。每段最多录音 30 秒，读完点「结束录音」。请在平时使用语音输入的地方录制，避免其他人同时说话。")
                .muted();
            if ui
                .switch(&mut self.settings.engine.use_voiceprint, "启用声纹门控")
                .changed()
            {
                self.mark_settings_dirty();
            }
            ui.field("严格度")
                .description("宽松更容易通过，严格更不容易被其他人触发")
                .children(|ui| {
                    let changed = ui.segmented(&mut self.settings.engine.strictness).children(|group| {
                        group.item("relaxed".to_string(), "宽松");
                        group.item("standard".to_string(), "标准");
                        group.item("strict".to_string(), "严格");
                    });
                    if changed {
                        self.mark_settings_dirty();
                    }
                });
            ui.text("录音设备与识别页共用当前麦克风设置。").muted();
            ui.field("声纹文件")
                .description("默认保存在程序数据目录，可改成任意路径")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.engine.voiceprint_path)
                        .placeholder("voiceprint.json")
                        .changed()
                    {
                        self.mark_settings_dirty();
                    }
                });
        });

        self.section_voiceprint_record(ui);
    }
}
