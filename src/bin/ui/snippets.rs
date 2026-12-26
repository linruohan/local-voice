use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn section_snippets(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("添加模板").text_sm();
            ui.text("只有模板键说出口令才会展开。普通听写说同一句不会插入模板。")
                .muted();
            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.learn.new_trigger)
                    .placeholder("口令，如 插入日报模板");
                ui.text_input(&mut self.learn.new_body)
                    .placeholder("展开后的文字");
                if ui.button("添加模板").clicked() {
                    if self
                        .learn
                        .snippets
                        .add(&self.learn.new_trigger, &self.learn.new_body)
                    {
                        self.learn.new_trigger.clear();
                        self.learn.new_body.clear();
                        self.save_snippets();
                        self.status = "已保存模板".to_string();
                    } else {
                        self.status = "口令和正文都要填写，正文只能含换行".to_string();
                    }
                }
            });
        });

        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("已有模板").text_sm();
            if self.learn.snippets.items.is_empty() {
                ui.text("还没有模板").muted();
            } else {
                let mut remove: Option<String> = None;
                let mut edit: Option<(String, String)> = None;
                for item in &self.learn.snippets.items {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(&item.trigger);
                        ui.text(&item.body).muted();
                        ui.spacer();
                        if ui.button("编辑").small().clicked() {
                            edit = Some((item.trigger.clone(), item.body.clone()));
                        }
                        if ui.button("删除").small().clicked() {
                            remove = Some(item.trigger.clone());
                        }
                    });
                }
                if let Some((trigger, body)) = edit {
                    self.learn.new_trigger = trigger;
                    self.learn.new_body = body;
                    self.status = "改好后点添加模板即可覆盖".to_string();
                }
                if let Some(trigger) = remove {
                    self.learn.snippets.remove(&trigger);
                    self.save_snippets();
                }
            }
        });
    }
}
