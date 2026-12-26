use local_voice::dictionary::Dictionary;

use super::{file_stamp, VoiceApp};

impl VoiceApp {
    pub(super) fn save_dictionary(&mut self) {
        self.learn.import_backup = None;
        self.rebuild_dictionary_rows();
        match self.dictionary.save(&Dictionary::path_in(&self.home)) {
            Ok(()) => {
                // Hot-swap into the running session: corrections apply to the
                // very next partial/segment without reloading any model.
                if let Some(session) = &self.runtime.session {
                    session.set_dictionary(self.dictionary.clone());
                }
                self.dictionary_stamp = file_stamp(&Dictionary::path_in(&self.home));
                self.status = "词库已保存，已实时生效".to_string();
            }
            Err(error) => self.status = format!("词库保存失败：{error}"),
        }
    }

    pub(super) fn save_literals(&mut self) {
        if let Err(error) = self
            .learn
            .literals
            .save(&local_voice::literal::LiteralBook::path_in(&self.home))
        {
            self.status = format!("文本替换保存失败：{error}");
        } else {
            self.literals_stamp =
                file_stamp(&local_voice::literal::LiteralBook::path_in(&self.home));
            let polish = self.polish_options();
            if let Some(session) = &self.runtime.session {
                session.set_polish(polish.clone());
            }
            self.runtime.last_polish = polish;
            self.runtime.polish_dirty = false;
        }
    }

    pub(super) fn save_snippets(&mut self) {
        if let Err(error) = self
            .learn
            .snippets
            .save(&local_voice::snippets::SnippetBook::path_in(&self.home))
        {
            self.status = format!("模板保存失败：{error}");
        } else {
            self.snippets_stamp =
                file_stamp(&local_voice::snippets::SnippetBook::path_in(&self.home));
        }
    }
}
