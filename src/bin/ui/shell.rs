use cpui::{App, AppControl, Ui, Window};

use super::{correction_id, Section, VoiceApp};

impl VoiceApp {
    /// Sidebar caption: the draft engine when X-ASR is actually loaded,
    /// otherwise the final model that runs (the automatic fallback included).
    fn engine_label(&self) -> String {
        if self.settings.streaming_needed() {
            return "X-ASR · 全本地".to_string();
        }
        let model = local_voice::models::AsrModel::effective(
            &self.jobs.store,
            &self.settings.engine.asr_model,
            &self.settings.models.disabled_models,
        )
        .unwrap_or_else(|| local_voice::models::AsrModel::from_id(&self.settings.engine.asr_model));
        let name = match model {
            local_voice::models::AsrModel::SenseVoice => "SenseVoice",
            local_voice::models::AsrModel::Qwen3 => "Qwen3-ASR",
        };
        format!("{name} · 全本地")
    }
}

impl App for VoiceApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.waker = Some(ui.waker());
        // The headless harness draws with ui() only and never calls update().
        #[cfg(test)]
        {
            self.poll_events();
            self.poll_background();
            self.poll_auto_learn();
        }

        if ui.window() == correction_id() {
            self.correction_window(ui);
            return;
        }

        ui.column().fill().children(|ui| {
            ui.row().fill().items_start().children(|ui| {
                ui.column()
                    .w(190)
                    .h_fill()
                    .p(12)
                    .gap(2)
                    .justify_start()
                    .children(|ui| {
                        ui.heading("本地语音输入").text_sm();
                        ui.text(self.engine_label()).muted();
                        ui.separator();
                        let mut chosen = self.section;
                        for section in Section::ALL {
                            ui.sidebar_item(&mut chosen, section, section.label());
                        }
                        self.section = chosen;
                        ui.spacer();
                        if let Some(version) = &self.jobs.sherpa_version {
                            ui.text(format!("sherpa {version}")).muted().text_sm();
                        }
                        if self.runtime.ready {
                            ui.badge("就绪").success();
                        } else {
                            ui.badge("未就绪");
                        }
                    });

                ui.column().fill().children(|ui| {
                    ui.row().p(16).gap(10).w_fill().children(|ui| {
                        ui.heading(self.section.label());
                        ui.spacer();
                        if self.runtime.recording {
                            ui.badge("正在听").danger();
                        }
                    });
                    ui.separator();
                    ui.scroll().h_fill().p(20).gap(14).children(|ui| {
                        // The harness only draws the main window. The real
                        // correction UI lives in its own always-on-top window.
                        #[cfg(test)]
                        self.correction_overlay(ui);
                        match self.section {
                            Section::Recognition => self.section_recognition(ui),
                            Section::HoldKey => self.section_hold(ui),
                            Section::Dictionary => self.section_dictionary(ui),
                            Section::Snippets => self.section_snippets(ui),
                            Section::Voiceprint => self.section_voiceprint(ui),
                            Section::Models => self.section_models(ui),
                        }
                    });
                    ui.separator();
                    self.status_bar(ui);
                });
            });
        });

        self.auto_save();
        self.refresh_heartbeat_pace();
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window == correction_id() {
            self.learn.correction = None;
            return true;
        }
        self.stop_live_capture();
        true
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.run_update(app);
    }
}
