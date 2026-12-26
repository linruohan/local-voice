use cpui::Ui;
use local_voice::dictionary::Dictionary;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn dict_terms_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("词条").text_sm();
            ui.text(format!(
                "已添加（保存在 {}）",
                Dictionary::path_in(&self.home).display()
            ))
            .muted();

            if self.learn.dictionary_rows.is_empty() {
                ui.text("还没有词条").muted();
            } else {
                let mut remove: Option<String> = None;
                let mut edit: Option<(String, String)> = None;
                for (term, variants) in &self.learn.dictionary_rows {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(term);
                        ui.text(variants).muted();
                        ui.spacer();
                        if ui.button("编辑").small().clicked() {
                            edit = Some((term.clone(), variants.clone()));
                        }
                        if ui.button("删除").small().clicked() {
                            remove = Some(term.clone());
                        }
                    });
                }
                if let Some((term, variants)) = edit {
                    self.learn.new_term = term;
                    self.learn.new_variant = if variants == "—" {
                        String::new()
                    } else {
                        variants
                            .split('，')
                            .filter(|part| !part.starts_with("候选:"))
                            .collect::<Vec<_>>()
                            .join("，")
                    };
                    self.status = "改好错法后点添加，会更新这个词条".to_string();
                }
                if let Some(term) = remove {
                    self.dictionary.remove(&term);
                    self.save_dictionary();
                }
            }

            if !self.dictionary.pending.is_empty() {
                ui.separator();
                ui.text("待确认候选").muted();
                let pending = self.dictionary.pending.clone();
                let mut confirm: Option<(String, String)> = None;
                let mut forget: Option<(String, String)> = None;
                for item in pending {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(format!(
                            "{} → {}（见过 {} 次）",
                            item.from, item.to, item.seen
                        ));
                        ui.spacer();
                        if ui.button("确认").small().clicked() {
                            confirm = Some((item.from.clone(), item.to.clone()));
                        }
                        if ui.button("丢掉").small().clicked() {
                            forget = Some((item.from.clone(), item.to.clone()));
                        }
                    });
                }
                if let Some((from, to)) = confirm {
                    if self.dictionary.confirm_pending(&from, &to) {
                        self.save_dictionary();
                        self.status = format!("已确认 {from} → {to}");
                    }
                } else if let Some((from, to)) = forget {
                    if self.dictionary.drop_pending(&from, &to) {
                        self.save_dictionary();
                        self.status = format!("已丢掉 {from} → {to}");
                    }
                }
            }
        });
    }
}
