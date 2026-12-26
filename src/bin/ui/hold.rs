use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn section_hold(&mut self, ui: &mut Ui<'_>) {
        self.hold_keys_card(ui);
        self.hold_dictation_card(ui);
        self.hold_typing_card(ui);
    }
}
