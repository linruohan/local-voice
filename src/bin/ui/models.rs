use cpui::{Color, Ui};

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn section_models(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("模型状态").text_sm();
            ui.field("模型目录")
                .description("留空用默认 %APPDATA%\\local-voice\\models")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.models.models_dir)
                        .placeholder("默认目录")
                        .changed()
                    {
                        self.mark_settings_dirty();
                    }
                });
            ui.text(self.jobs.store.models_dir().display().to_string())
                .muted();

            for (file, installed, present) in &self.jobs.models {
                ui.row().gap(8).w_fill().children(|ui| {
                    ui.text(*file);
                    ui.spacer();
                    if *installed {
                        ui.badge("已安装").success();
                    } else if *present {
                        ui.badge("未检测");
                    } else {
                        ui.badge("缺失").danger();
                    }
                });
            }

            if let Some(problem) = &self.jobs.model_problem {
                ui.text(problem).text_color(Color::hex(0xF87171));
            }
        });

        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("下载与导入").text_sm();
            ui.field("导入目录")
                .description("按 sha256 匹配，可从 Cindy 的 voice-models 目录补齐声纹模型")
                .children(|ui| {
                    ui.text_input(&mut self.jobs.import_dir)
                        .placeholder("例如 %APPDATA%\\Cindy\\voice-models");
                });
            ui.row().gap(8).children(|ui| {
                if ui
                    .button("下载缺失模型")
                    .primary()
                    .disabled(self.downloading() || self.importing() || self.verifying())
                    .clicked()
                {
                    self.download_models();
                }
                if ui
                    .button("从目录导入")
                    .disabled(self.downloading() || self.importing() || self.verifying())
                    .clicked()
                {
                    self.import_models();
                }
                if ui
                    .button("检测模型")
                    .disabled(self.downloading() || self.importing() || self.verifying())
                    .clicked()
                {
                    self.verify_models();
                }
                if self.downloading() {
                    ui.text("下载中…").muted();
                }
                if self.importing() {
                    ui.text("导入中…").muted();
                }
            });
            ui.text("下载源：HuggingFace（边下边做 sha256 校验，中断后从断点续传）。声纹模型没有同校验和镜像，需导入或单独拉取。")
                .muted();
        });
    }
}
