use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn recognition_polish_fields(&mut self, ui: &mut Ui<'_>) {
        ui.field("数字写法")
            .description("把「三点」「百分之七十六」收成 3、76%；算式模式还会把加减乘除收成符号")
            .children(|ui| {
                let options = vec![
                    ("math".to_string(), "数字和算式".to_string()),
                    ("arabic".to_string(), "只转数字".to_string()),
                    ("off".to_string(), "保持汉字".to_string()),
                ];
                if ui
                    .select(&mut self.settings.polish.number_style, &options)
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("字母拼读")
            .description("把 H T M L 收成 HTML；known 只合并常见缩写，always 合并所有拆开的字母")
            .children(|ui| {
                let options = vec![
                    ("known".to_string(), "常见缩写".to_string()),
                    ("always".to_string(), "全部合并".to_string()),
                    ("off".to_string(), "保持拆开".to_string()),
                ];
                if ui
                    .select(&mut self.settings.polish.join_letters, &options)
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("大写拼读")
            .description("把词典里没有的 X Y Z 也收成 XYZ")
            .children(|ui| {
                if ui
                    .switch(
                        &mut self.settings.polish.join_spaced_uppercase,
                        "合并大写字母",
                    )
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("额外缩写")
            .description("逗号分隔，参与字母合并和热词，例如 XYZ, KVM")
            .children(|ui| {
                if ui
                    .text_input(&mut self.settings.polish.letter_words)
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
                    self.settings.engine.hotword_score = tenths as f32 / 10.0;
                    self.mark_settings_dirty();
                }
            });
        ui.field("实时草稿")
            .description("流式模式下边说边出草稿；关闭后仍等松开再给出最终文本")
            .children(|ui| {
                if ui
                    .switch(&mut self.settings.engine.live_preview, "显示实时草稿")
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("空闲卸载")
            .description("空闲一段时间后释放模型内存；0 表示一直常驻。下次按键会重新加载")
            .children(|ui| {
                let mut seconds = self.settings.engine.idle_unload_seconds as i32;
                if ui.slider(&mut seconds, 0..=3600).changed() {
                    self.settings.engine.idle_unload_seconds = if seconds <= 0 {
                        0
                    } else {
                        seconds.max(30) as u32
                    };
                    self.mark_settings_dirty();
                }
            });
    }
}
