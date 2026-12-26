use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn hold_dictation_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("听写行为").text_sm();
            ui.form().children(|ui| {
                ui.field("填充词")
                    .description("定稿时去掉单独成句的「呃，」「那个，」「就是说，」")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.polish.remove_fillers, "去掉填充词")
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
                            .switch(&mut self.settings.polish.speech_repair, "整理明确改口")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("停顿预整理")
                    .description("说话中途安静约半秒时先整理当前草稿，再开口就丢掉。默认关闭")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.polish.pause_precompute, "停顿时预整理")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("保守尾音")
                    .description("末字不稳时多补一段解码静音。默认关闭")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.polish.conservative_tail, "加长解码静音")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("定稿标点")
                    .description("中文句子结尾没有标点时补上句号")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.polish.final_punctuation, "定稿补句号")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("上下文热词")
                    .description("原生输入框里光标附近已出现的词库词，本场优先加权")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.polish.context_hotwords, "读取附近文字")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                self.hold_timing_fields(ui);
            });
        });
    }
}
