use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn section_dictionary(&mut self, ui: &mut Ui<'_>) {
        self.dict_manage_card(ui);
        self.dict_learn_card(ui);
        self.dict_trial_card(ui);
        self.dict_literal_card(ui);
        self.dict_terms_card(ui);
    }
}
