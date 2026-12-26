use std::time::Instant;

use local_voice::config::settings_path;
use local_voice::dictionary::Dictionary;
use local_voice::models::Store;

use super::{file_stamp, VoiceApp};

impl VoiceApp {
    pub(super) fn refresh_file_stamps(&mut self) {
        self.settings_stamp = file_stamp(&settings_path(&self.home));
        self.dictionary_stamp = file_stamp(&Dictionary::path_in(&self.home));
        self.snippets_stamp = file_stamp(&local_voice::snippets::SnippetBook::path_in(&self.home));
        self.literals_stamp = file_stamp(&local_voice::literal::LiteralBook::path_in(&self.home));
    }

    pub(super) fn polish_options(&self) -> local_voice::rewrite::PolishOptions {
        let mut options = local_voice::rewrite::PolishOptions::from_settings(&self.settings);
        options.literals = self.learn.literals.pairs();
        options
    }

    pub(super) fn stop_live_capture(&mut self) {
        if self.runtime.recording {
            self.release();
        }
        if let Some(mut recorder) = self.jobs.recorder.take() {
            let _ = recorder.stop();
        }
        self.jobs.enroll_slot = None;
    }

    pub(super) fn auto_save(&mut self) {
        if self.saved {
            return;
        }
        self.settings.clamp();
        match self.settings.save(&settings_path(&self.home)) {
            Ok(()) => {
                self.saved = true;
                self.settings_stamp = file_stamp(&settings_path(&self.home));
                self.apply_runtime_settings();
            }
            Err(error) => {
                self.status = format!("设置保存失败：{error}");
            }
        }
    }

    pub(super) fn apply_runtime_settings(&mut self) {
        if self.runtime.recording
            || self.jobs.recorder.is_some()
            || self.verifying()
            || self.downloading()
            || self.importing()
            || self.enrolling()
        {
            return;
        }
        let models = self.settings.models_path(&self.home);
        if models != self.jobs.store.models_dir() {
            self.jobs.store = Store::with_models_dir(self.home.clone(), models);
            self.refresh_models();
            self.jobs.auto_verified = false;
            self.reset_session();
        }
        self.check_engine_key();
        if self.runtime.polish_dirty || !self.saved {
            let polish = self.polish_options();
            if polish != self.runtime.last_polish {
                if let Some(session) = &self.runtime.session {
                    session.set_polish(polish.clone());
                }
                self.runtime.last_polish = polish;
            }
            self.runtime.polish_dirty = false;
        }
        local_voice::hotkey::set_word_shortcuts(self.settings.learn.word_shortcuts);
        local_voice::hotkey::set_correction_shortcut(self.settings.learn.correction_shortcut);
        self.learn.temp_words.expire(Instant::now());
    }
}
