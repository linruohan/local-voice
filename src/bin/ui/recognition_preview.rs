use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn recognition_preview_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("运行预览").text_sm();
            if self.runtime.partial.is_empty() && self.runtime.last.is_empty() {
                ui.text("按住听写键说话后，草稿和最近一次识别会出现在这里。")
                    .muted();
            }
            if !self.runtime.partial.is_empty() {
                ui.text("实时草稿").muted();
                ui.text(&self.runtime.partial);
            }
            if !self.runtime.last.is_empty() {
                ui.text("最近一次识别").muted();
                ui.text(&self.runtime.last);
            }
        });
    }
}
