use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn hold_timing_fields(&mut self, ui: &mut Ui<'_>) {
        ui.field("预卷收音")
            .description("模型仍在时保持麦克风，按下前保留最近一段音频。0 表示说完就关麦")
            .children(|ui| {
                let mut millis = self.settings.keys.preroll_ms as i32;
                if ui.slider(&mut millis, 0..=1000).changed() {
                    self.settings.keys.preroll_ms = if millis <= 0 {
                        0
                    } else {
                        millis.max(100) as u32
                    };
                    self.mark_settings_dirty();
                }
            });
        ui.field("缩写热词")
            .description("把 HTML 这类缩写直接交给流式解码")
            .children(|ui| {
                if ui
                    .switch(&mut self.settings.engine.letter_hotwords, "缩写进入热词")
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
        ui.field("短句补录")
            .description("按住短于该毫秒时，松手后再采一段尾音")
            .children(|ui| {
                let mut hold = self.settings.keys.short_hold_ms as i32;
                if ui.slider(&mut hold, 0..=3000).changed() {
                    self.settings.keys.short_hold_ms = hold.max(0) as u32;
                    self.mark_settings_dirty();
                }
                let mut tail = self.settings.keys.tail_grace_ms as i32;
                if ui.slider(&mut tail, 200..=5000).changed() {
                    self.settings.keys.tail_grace_ms = tail as u32;
                    self.mark_settings_dirty();
                }
            });
        ui.field("开关静音停止")
                    .description("按一下开关模式下，结合人声检测，静音达到设定毫秒就自动结束。还没听到人声时至少等 3 秒。0 表示关闭")
                    .children(|ui| {
                        let mut millis = self.settings.keys.toggle_silence_ms as i32;
                        if ui.slider(&mut millis, 0..=10000).changed() {
                            self.settings.keys.toggle_silence_ms = if millis <= 0 {
                                0
                            } else {
                                millis.max(800) as u32
                            };
                            self.mark_settings_dirty();
                        }
                    });
    }
}
