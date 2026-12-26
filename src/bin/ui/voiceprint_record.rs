use cpui::Ui;
use local_voice::audio::TARGET_RATE;
use local_voice::enroll::Recorder;

use super::{VoiceApp, PASSAGES};

impl VoiceApp {
    pub(super) fn section_voiceprint_record(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("朗读录音").text_sm();
            for (index, &passage) in PASSAGES.iter().enumerate() {
                ui.card().p(12).gap(6).w_fill().children(|ui| {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(format!("第 {} / 3 段", index + 1));
                        if let Some(clip) = self.jobs.clips[index].as_ref() {
                            let seconds = clip.len() as f32 / TARGET_RATE as f32;
                            ui.text(format!("已录好 {seconds:.1} 秒")).muted();
                            ui.spacer();
                            if ui
                                .button("重录")
                                .small()
                                .disabled(self.jobs.recorder.is_some() || self.enrolling())
                                .clicked()
                            {
                                self.jobs.clips[index] = None;
                            }
                        } else {
                            ui.spacer();
                            let busy = self.jobs.recorder.is_some();
                            if self.jobs.recorder.is_some() && self.jobs.enroll_slot == Some(index)
                            {
                                if let Some(recorder) = &self.jobs.recorder {
                                    ui.text(format!("已录 {:.1} 秒", recorder.recorded_seconds()))
                                        .muted();
                                }
                                if ui.button("结束录音").primary().clicked() {
                                    self.finish_enroll_recording();
                                }
                            } else if !busy
                                && !self.runtime.recording
                                && !self.enrolling()
                                && ui.button("开始朗读").clicked()
                            {
                                match Recorder::start(self.settings.device_name().as_deref(), 30.0)
                                {
                                    Ok(recorder) => {
                                        self.jobs.recorder = Some(recorder);
                                        self.jobs.enroll_slot = Some(index);
                                        self.status = "正在录音，读完后点「结束录音」".to_string();
                                    }
                                    Err(error) => self.status = format!("无法录音：{error}"),
                                }
                            } else if busy {
                                ui.text("先完成上一段").muted();
                            } else if self.runtime.recording {
                                ui.text("先结束当前听写").muted();
                            }
                        }
                    });
                    ui.text(passage).muted();
                });
            }

            ui.row().gap(8).children(|ui| {
                let ready = self.recorded_clip_count() == 3
                    && !self.enrolling()
                    && !self.runtime.recording
                    && !self.downloading()
                    && !self.importing()
                    && !self.verifying();
                if ui
                    .button("生成并保存声纹")
                    .primary()
                    .disabled(!ready)
                    .clicked()
                {
                    self.start_enrollment();
                }
                if ui
                    .button("清空录制")
                    .disabled(self.recorded_clip_count() == 0 && self.jobs.recorder.is_none())
                    .clicked()
                {
                    if let Some(mut recorder) = self.jobs.recorder.take() {
                        let _ = recorder.stop();
                    }
                    self.jobs.enroll_slot = None;
                    self.jobs.clips = [None, None, None];
                    self.status = "已清空录制".to_string();
                }
                if self.enrolling() {
                    ui.text("正在生成…").muted();
                }
            });
        });
    }
}
