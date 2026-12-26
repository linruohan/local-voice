use cpui::Ui;
use local_voice::enroll;

use super::VoiceApp;

fn language_options() -> &'static [(String, String)] {
    static OPTIONS: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    OPTIONS.get_or_init(|| {
        [
            ("auto", "自动"),
            ("zh", "中文"),
            ("en", "英语"),
            ("ja", "日语"),
            ("ko", "韩语"),
            ("yue", "粤语"),
        ]
        .into_iter()
        .map(|(value, label)| (value.to_string(), label.to_string()))
        .collect()
    })
}

impl VoiceApp {
    fn device_picker(&mut self, ui: &mut Ui<'_>) {
        ui.row().gap(8).w_fill().children(|ui| {
            if ui
                .select(&mut self.settings.engine.device, &self.device_options)
                .changed()
            {
                self.mark_settings_dirty();
            }
            if ui.button("刷新设备").small().clicked() {
                self.devices = enroll::input_devices();
                self.rebuild_device_options();
                self.status = format!("找到 {} 个输入设备", self.devices.len());
            }
        });
    }

    pub(super) fn section_recognition(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("引擎设置").text_sm();
            ui.form().children(|ui| {
                ui.field("语言").children(|ui| {
                    if ui
                        .select(&mut self.settings.engine.language, language_options())
                        .changed()
                    {
                        self.mark_settings_dirty();
                    }
                });
                ui.field("麦克风").children(|ui| {
                    self.device_picker(ui);
                });
                ui.field("识别方式")
                    .description(
                        "流式只加载 X-ASR，边说边出字；非流式只加载 SenseVoice，松开后再识别",
                    )
                    .children(|ui| {
                        let changed =
                            ui.segmented(&mut self.settings.engine.asr_mode)
                                .children(|group| {
                                    group.item("streaming".to_string(), "流式");
                                    group.item("offline".to_string(), "非流式");
                                });
                        if changed {
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("线程数")
                    .description("识别线程，最多 4 个")
                    .children(|ui| {
                        let mut threads = self.settings.engine.threads;
                        if ui.slider(&mut threads, 1..=4).changed() {
                            self.settings.engine.threads = threads;
                            self.mark_settings_dirty();
                        }
                    });
                ui.field("断句")
                    .description("边说边断句，逐句出字；关闭后松开按键一次性识别整段（最长 30 秒）")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.engine.use_vad, "启用 VAD")
                            .changed()
                        {
                            self.mark_settings_dirty();
                        }
                    });
                self.recognition_polish_fields(ui);
            });
        });

        self.recognition_preview_card(ui);
    }
}
