use std::time::Instant;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn press_hotwords(&mut self) {
        let Some(session) = &self.runtime.session else {
            return;
        };
        let mut terms = self.dictionary.hotword_terms();
        terms.extend(self.settings.letter_word_list());
        let app = local_voice::field::foreground_app();
        let mut context = self.learn.temp_words.active(&app, Instant::now());
        for term in self.recent_terms(&app) {
            if context.len() >= 8 {
                break;
            }
            if !context.iter().any(|known| known == &term) {
                context.push(term);
            }
        }
        for term in &context {
            if !terms.iter().any(|known| known == term) {
                terms.push(term.clone());
            }
        }
        if self.settings.polish.context_hotwords {
            if let Some(nearby) = local_voice::field::nearby_context() {
                for term in local_voice::field::context_terms(&nearby, &terms, 8) {
                    if context.len() >= 8 {
                        break;
                    }
                    if !context.iter().any(|known| known == &term) {
                        context.push(term);
                    }
                }
            }
        }
        if local_voice::field::code_editor_focused() {
            for term in local_voice::field::ascii_terms(&terms, 8) {
                if context.len() >= 8 {
                    break;
                }
                if !context.iter().any(|known| known == &term) {
                    context.push(term);
                }
            }
        }
        session.set_context_terms(context);
    }
}
