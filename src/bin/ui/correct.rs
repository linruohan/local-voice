use std::time::Instant;

use cpui::AppControl;

use super::{CorrectionTarget, VoiceApp, WordAction};

impl VoiceApp {
    pub(super) fn apply_word_shortcut(&mut self, action: WordAction) {
        if !self.settings.learn.word_shortcuts {
            return;
        }
        if self.runtime.recording || self.capturing() {
            self.status = "听写或改键进行中，先选词再按快捷键".to_string();
            return;
        }
        let selected = match local_voice::field::confirmed_selected_word(
            self.settings.typing.selection_clipboard,
        ) {
            Ok(term) => term,
            Err(reason) => {
                self.status = reason.to_string();
                return;
            }
        };
        let term = selected.trim();
        if !local_voice::words::is_short_word(term) {
            self.status = "请选中一个 2–32 字的短词，不要选整句或路径".to_string();
            return;
        }
        let term = term.to_string();
        let app = local_voice::field::foreground_app();
        match action {
            WordAction::Remember => {
                if self.dictionary.add_term(&term) {
                    self.save_dictionary();
                    self.status = format!("已记住 {term}，下次听写可用");
                } else {
                    self.status = format!("{term} 已在个人词库中");
                }
            }
            WordAction::Temporary => {
                self.learn.temp_words.remember(&app, &term, Instant::now());
                self.status = format!("已临时记住 {term}，当前应用 30 分钟内有效");
            }
            WordAction::Forget => {
                if self.learn.temp_words.forget(&term) {
                    self.status = format!("已去掉临时词 {term}");
                } else if self.dictionary.undo_auto_term(&term) {
                    self.save_dictionary();
                    self.status = format!("已撤销自动学到的 {term}");
                } else if self.dictionary.shortcut_removable(&term) && self.dictionary.remove(&term)
                {
                    self.save_dictionary();
                    self.status = format!("已从个人词库移除 {term}");
                } else {
                    self.status = format!("没有可撤销的 {term}");
                }
            }
        }
    }

    pub(super) fn begin_correction(&mut self, app: &mut AppControl<'_>) {
        let snapshot = local_voice::field::snapshot_focus();
        let selected = local_voice::field::selected_text_with_clipboard(
            self.settings.typing.selection_clipboard,
        );
        let Some(original) = selected.filter(|text| !text.trim().is_empty()) else {
            self.status = "先选中要纠正的词，再按纠错键".to_string();
            return;
        };
        let nearby = snapshot
            .as_ref()
            .filter(|item| item.native)
            .map(|item| item.nearby())
            .unwrap_or_default();
        self.learn.correction_suggestions = self.dictionary.suggest(&original, &nearby, 5);
        self.runtime.last = original.clone();
        self.runtime.corrected = original.clone();
        self.runtime.corrected_mirror = original.clone();
        self.runtime.corrected_dirty = false;
        self.learn.correction = snapshot.map(|snapshot| CorrectionTarget {
            hwnd: snapshot.hwnd,
            start: snapshot.sel_start,
            end: snapshot.sel_end,
            native: snapshot.native,
            original: original.clone(),
        });
        if self.learn.correction.is_none() {
            self.learn.correction = Some(CorrectionTarget {
                hwnd: 0,
                start: 0,
                end: 0,
                native: false,
                original,
            });
        }
        self.open_correction(app);
        self.status = "改好选中的词后，可只改这次或记住纠错".to_string();
    }
}
