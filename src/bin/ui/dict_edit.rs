use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn dict_edit_rows(&mut self, ui: &mut Ui<'_>) {
        ui.row().gap(8).w_fill().children(|ui| {
            ui.text_input(&mut self.learn.new_term)
                .placeholder("词条，如 JSON");
            ui.text_input(&mut self.learn.new_variant)
                .placeholder("常见错法，如 杰森（可留空）");
            if ui.button("添加").clicked() {
                let term = self.learn.new_term.trim().to_string();
                let variant = self.learn.new_variant.clone();
                if term.is_empty() {
                    self.status = "先填词条".to_string();
                } else if self.dictionary.term(&term).is_some() && !variant.trim().is_empty() {
                    if self.dictionary.replace_variants(&term, &variant) {
                        self.save_dictionary();
                        self.status = format!("已更新 {term} 的错法");
                    }
                    self.learn.new_term.clear();
                    self.learn.new_variant.clear();
                } else if !variant.trim().is_empty()
                    && self
                        .dictionary
                        .variant_owner(&variant)
                        .is_some_and(|owner| owner != term)
                {
                    self.learn.conflict_variant = variant;
                    self.status = format!(
                        "「{}」已属于「{}」，可移到当前词条",
                        self.learn.conflict_variant.trim(),
                        self.dictionary
                            .variant_owner(&self.learn.conflict_variant)
                            .unwrap_or("")
                    );
                } else {
                    self.dictionary.add_term(&term);
                    if !variant.trim().is_empty() {
                        self.dictionary.add_variants(&term, &variant);
                    }
                    self.learn.new_term.clear();
                    self.learn.new_variant.clear();
                    self.learn.conflict_variant.clear();
                    self.save_dictionary();
                }
            }
        });
        if !self.learn.conflict_variant.is_empty() && ui.button("移到这个词条").clicked() {
            let term = self.learn.new_term.trim().to_string();
            if self
                .dictionary
                .move_variant(&self.learn.conflict_variant, &term)
            {
                self.learn.new_term.clear();
                self.learn.new_variant.clear();
                self.learn.conflict_variant.clear();
                self.save_dictionary();
            }
        }
        ui.row().gap(8).w_fill().children(|ui| {
            ui.text_input(&mut self.learn.new_alias)
                .placeholder("候选别名，只加权不替换");
            if ui.button("添加候选").clicked() {
                let term = self.learn.new_term.trim().to_string();
                let alias = self.learn.new_alias.trim().to_string();
                if term.is_empty() || alias.is_empty() {
                    self.status = "先填词条和候选别名".to_string();
                } else if self.dictionary.add_alias(&term, &alias) {
                    self.learn.new_alias.clear();
                    self.save_dictionary();
                } else {
                    self.status = "候选别名没有加上".to_string();
                }
            }
        });
        self.dict_io_rows(ui);
    }
}
