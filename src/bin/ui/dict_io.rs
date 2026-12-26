use cpui::Ui;
use local_voice::dictionary::Dictionary;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn dict_io_rows(&mut self, ui: &mut Ui<'_>) {
        ui.row().gap(8).w_fill().children(|ui| {
            ui.text_input(&mut self.learn.dict_path)
                .placeholder("词库文件路径");
            let _ = ui.switch(&mut self.learn.import_replace, "导入时替换");
            if ui.button("导出词库").clicked() {
                match self
                    .dictionary
                    .save(std::path::Path::new(self.learn.dict_path.trim()))
                {
                    Ok(()) => self.status = "词库已导出".to_string(),
                    Err(error) => self.status = format!("导出失败：{error:#}"),
                }
            }
            if ui.button("导入词库").clicked() {
                let backup = self.dictionary.clone();
                let incoming = Dictionary::load(std::path::Path::new(self.learn.dict_path.trim()));
                let added = if self.learn.import_replace {
                    self.dictionary.replace_from(&incoming)
                } else {
                    self.dictionary.merge_from(&incoming)
                };
                self.save_dictionary();
                self.learn.import_backup = Some(backup);
                self.status = if self.learn.import_replace {
                    format!("已替换为 {added} 项")
                } else {
                    format!("已合并 {added} 项")
                };
            }
            if self.learn.import_backup.is_some() && ui.button("撤销导入").clicked() {
                if let Some(backup) = self.learn.import_backup.take() {
                    self.dictionary = backup;
                    self.save_dictionary();
                    self.status = "已撤销最近一次导入".to_string();
                }
            }
        });
    }
}
