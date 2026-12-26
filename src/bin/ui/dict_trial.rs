use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn dict_trial_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("试句").text_sm();
            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.learn.trial_text)
                    .placeholder("试句，如 把这个杰森存一下");
                if ui.button("试句预览").clicked() {
                    let polished = local_voice::rewrite::polish(
                        &self.learn.trial_text,
                        &self.dictionary,
                        &self.polish_options(),
                    );
                    self.learn.trial_result = local_voice::rewrite::finish_sentence(
                        &polished,
                        self.settings.polish.final_punctuation,
                    );
                    self.learn.trial_hits =
                        self.dictionary.correct_counted(&self.learn.trial_text).1;
                }
            });
            if !self.learn.trial_result.is_empty() {
                ui.text(&self.learn.trial_result);
                ui.text(format!("词库命中 {} 处", self.learn.trial_hits))
                    .muted();
            }
        });
    }
}
