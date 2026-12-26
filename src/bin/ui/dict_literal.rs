use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn dict_literal_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("文本替换").text_sm();
            ui.text("固定说法按原文精确替换，不进入词库学习。近音写法只出现在建议和热词里，不会自动改字。")
                .muted();
            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.learn.new_literal_from)
                    .placeholder("原文，如 本地语音");
                ui.text_input(&mut self.learn.new_literal_to)
                    .placeholder("换成，如 local-voice");
                if ui.button("添加替换").clicked() {
                    if self
                        .learn.literals
                        .add(&self.learn.new_literal_from, &self.learn.new_literal_to)
                    {
                        self.learn.new_literal_from.clear();
                        self.learn.new_literal_to.clear();
                        self.save_literals();
                        self.status = "已保存文本替换".to_string();
                    } else {
                        self.status = "原文不能为空，也不能含换行".to_string();
                    }
                }
            });
            if self.learn.literals.rules.is_empty() {
                ui.text("还没有文本替换").muted();
            } else {
                let mut remove: Option<String> = None;
                for rule in &self.learn.literals.rules {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(&rule.from);
                        ui.text(&rule.to).muted();
                        ui.spacer();
                        if ui.button("删除").small().clicked() {
                            remove = Some(rule.from.clone());
                        }
                    });
                }
                if let Some(from) = remove {
                    self.learn.literals.remove(&from);
                    self.save_literals();
                }
            }
        });
    }
}
