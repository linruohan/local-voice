use cpui::{Color, Ui};

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn status_bar(&mut self, ui: &mut Ui<'_>) {
        if self.status != self.status_shown {
            if !self.status_shown.is_empty() {
                self.status_history.insert(0, self.status_shown.clone());
                self.status_history.truncate(4);
            }
            self.status_shown = self.status.clone();
        }
        ui.column().gap(4).w_fill().children(|ui| {
            ui.row().gap(10).w_fill().children(|ui| {
                match self.status_level() {
                    super::StatusLevel::Error => {
                        ui.badge("错误").danger();
                        ui.text(&self.status).text_color(Color::hex(0xF87171));
                    }
                    super::StatusLevel::Warning => {
                        ui.badge("注意");
                        ui.text(&self.status);
                    }
                    super::StatusLevel::Progress => {
                        ui.badge("进行中");
                        ui.text(&self.status);
                    }
                    super::StatusLevel::Info => {
                        ui.text(&self.status).muted();
                    }
                }
                ui.spacer();
                let missing = self.missing_models();
                let unverified = self.unverified_models();
                if self.verifying() {
                    ui.badge("正在检测模型");
                } else if unverified > 0 {
                    ui.badge(format!("{unverified} 个模型未检测"));
                } else if missing > 0 {
                    ui.badge(format!("缺 {missing} 个模型")).danger();
                }
            });
            if let Some(problem) = &self.jobs.model_problem {
                ui.text(problem).text_color(Color::hex(0xF87171));
            }
            for past in &self.status_history {
                ui.text(past).muted().text_sm();
            }
        });
    }

    fn status_level(&self) -> super::StatusLevel {
        if self.job_in_progress() {
            return super::StatusLevel::Progress;
        }
        let status = self.status.as_str();
        if status.contains("失败")
            || status.contains("无法")
            || status.contains("不匹配")
            || status.contains("错误")
        {
            super::StatusLevel::Error
        } else if status.contains("请先")
            || status.contains("尚未")
            || status.contains("过期")
            || status.contains("先选中")
            || status.contains("先填写")
        {
            super::StatusLevel::Warning
        } else {
            super::StatusLevel::Info
        }
    }

    fn job_in_progress(&self) -> bool {
        self.downloading()
            || self.importing()
            || self.verifying()
            || self.enrolling()
            || self.capturing()
            || self.runtime.recording
    }
}
