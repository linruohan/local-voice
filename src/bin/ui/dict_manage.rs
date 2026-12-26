use cpui::Ui;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn dict_manage_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("词库管理").text_sm();
            ui.row().w_fill().children(|ui| {
                ui.text(format!(
                    "{} 词 / {} 种错法",
                    self.dictionary.entries.len(),
                    self.dictionary.variant_count()
                ))
                .muted();
                ui.spacer();
            });
            ui.text("把「杰森」改成「JSON」这类同音错词。手动添加立刻生效；从修改里学习要见到两次才会替换，改回去会撤销。")
                .muted();
            ui.row().gap(16).children(|ui| {
                if ui
                    .switch(&mut self.dictionary.enabled, "启用纠偏")
                    .changed()
                {
                    self.save_dictionary();
                }
                if ui
                    .switch(&mut self.dictionary.auto_learn, "自动学习")
                    .changed()
                {
                    self.save_dictionary();
                }
                if ui
                    .switch(&mut self.settings.learn.save_eval_cases, "记下改词评测样本")
                    .changed()
                {
                    self.mark_settings_dirty();
                }
            });
            ui.field("不学习的应用")
                .description("逗号分隔进程名，例如 keepass.exe。这些应用里的改字不会写入词库")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.learn.learn_skip_apps)
                        .placeholder("keepass.exe, bitwarden.exe")
                        .w_fill()
                        .changed()
                    {
                        self.mark_settings_dirty();
                    }
                });
            ui.field("选词快捷键")
                .description("选中短词后：Ctrl+Alt+F7 记住，Ctrl+Alt+F6 仅当前应用临时使用，Ctrl+Alt+F5 撤销")
                .children(|ui| {
                    if ui
                        .switch(&mut self.settings.learn.word_shortcuts, "启用选词快捷键")
                        .changed()
                    {
                        self.mark_settings_dirty();
                        local_voice::hotkey::set_word_shortcuts(self.settings.learn.word_shortcuts);
                    }
                    if self.settings.learn.word_shortcuts && self.settings.word_shortcut_conflict() {
                        ui.text("听写键、模板键或纠错键占用了 F5 到 F7，选词快捷键会抢这些键")
                            .muted();
                    }
                });
            ui.field("纠正上一句")
                .description("原生输入框整段仍对得上时，Ctrl+Alt+F8 改上一句的已知错法。需同时开启自动学习")
                .children(|ui| {
                    if ui
                        .switch(&mut self.settings.learn.correction_shortcut, "启用纠正上一句快捷键")
                        .changed()
                    {
                        self.mark_settings_dirty();
                        local_voice::hotkey::set_correction_shortcut(
                            self.settings.learn.correction_shortcut,
                        );
                    }
                });

            self.dict_edit_rows(ui);
        });
    }
}
