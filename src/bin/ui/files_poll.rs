use std::time::{Duration, Instant};

use local_voice::config::{settings_path, Settings};
use local_voice::dictionary::Dictionary;

use super::{file_stamp, VoiceApp};

impl VoiceApp {
    pub(super) fn poll_external_files(&mut self) {
        if self.runtime.recording || self.jobs.recorder.is_some() {
            return;
        }
        if self.runtime.last_file_poll.elapsed() < Duration::from_millis(2_000) {
            return;
        }
        self.runtime.last_file_poll = Instant::now();
        let settings_path = settings_path(&self.home);
        let settings_stamp = file_stamp(&settings_path);
        if self.saved && settings_stamp != self.settings_stamp {
            let (settings, problem) = Settings::load_reporting(&settings_path);
            self.settings = settings;
            self.settings.clamp();
            self.settings_stamp = settings_stamp;
            self.runtime.polish_dirty = true;
            self.reset_hotkey();
            if let Some(problem) = problem {
                self.status = problem;
            } else {
                self.status = "已重新载入设置".to_string();
            }
        }
        let dictionary_path = Dictionary::path_in(&self.home);
        let dictionary_stamp = file_stamp(&dictionary_path);
        if dictionary_stamp != self.dictionary_stamp {
            let (dictionary, problem) = Dictionary::load_reporting(&dictionary_path);
            self.dictionary = dictionary;
            self.rebuild_dictionary_rows();
            if let Some(session) = &self.runtime.session {
                session.set_dictionary(self.dictionary.clone());
            }
            self.dictionary_stamp = dictionary_stamp;
            if let Some(problem) = problem {
                self.status = problem;
            }
        }
        let snippets_path = local_voice::snippets::SnippetBook::path_in(&self.home);
        let snippets_stamp = file_stamp(&snippets_path);
        if snippets_stamp != self.snippets_stamp {
            self.learn.snippets = local_voice::snippets::SnippetBook::load(&snippets_path);
            self.snippets_stamp = snippets_stamp;
        }
        let literals_path = local_voice::literal::LiteralBook::path_in(&self.home);
        let literals_stamp = file_stamp(&literals_path);
        if literals_stamp != self.literals_stamp {
            self.learn.literals = local_voice::literal::LiteralBook::load(&literals_path);
            self.literals_stamp = literals_stamp;
            self.runtime.polish_dirty = true;
        }
    }
}
