use cpui::{Color, Ui};
use local_voice::models::{catalog_bytes, catalog_model, AsrModel};

use super::VoiceApp;

const MODEL_IDS: [&str; 3] = ["sensevoice", "qwen3-0.6b", "x-asr"];

fn human_bytes(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

impl VoiceApp {
    pub(super) fn section_models(&mut self, ui: &mut Ui<'_>) {
        let busy = self.downloading() || self.importing() || self.verifying();
        let mut pending_delete: Option<&'static str> = None;
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("模型下载与选择").text_sm();
            ui.text("按模型单独下载：先走 HuggingFace，失败自动换 hf-mirror；断点续传，下载后校验 sha256。选择后立即重新加载模型。")
                .muted();
            for id in MODEL_IDS {
                let Some(entry) = catalog_model(id) else {
                    continue;
                };
                let installed = entry.installed(&self.jobs.store);
                let partial = entry.partial(&self.jobs.store);
                let missing = catalog_bytes(&self.jobs.store, entry);
                let active = self.jobs.download_target.as_deref() == Some(entry.id);
                let is_final = matches!(entry.id, "sensevoice" | "qwen3-0.6b");
                let effective = AsrModel::effective(
                    &self.jobs.store,
                    &self.settings.engine.asr_model,
                    &self.settings.models.disabled_models,
                );
                let is_model = |model: AsrModel| {
                    effective == Some(model) && AsrModel::from_id(entry.id) == model
                };
                let streaming_mode = self.settings.streaming();
                let off = if is_final {
                    AsrModel::disabled(entry.id, &self.settings.models.disabled_models)
                } else {
                    !streaming_mode
                };
                let selected = if is_final {
                    is_model(AsrModel::from_id(entry.id))
                } else {
                    streaming_mode
                };
                // X-ASR only loads when something reads drafts (live preview,
                // long dictation, pause precompute); the card must not claim
                // it is in use otherwise.
                let draft_idle = !is_final && selected && !self.settings.streaming_needed();
                let fallback_used = is_final
                    && selected
                    && AsrModel::from_id(&self.settings.engine.asr_model) != AsrModel::from_id(entry.id);
                ui.column().gap(4).w_fill().children(|ui| {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(entry.label);
                        ui.text(human_bytes(entry.bytes())).muted();
                        ui.spacer();
                        if selected && !draft_idle {
                            ui.badge("当前使用").success();
                            if fallback_used {
                                ui.badge("自动回退");
                            }
                        }
                        if draft_idle {
                            ui.badge("未加载");
                        }
                        if off {
                            ui.badge("已关闭");
                        }
                        if installed {
                            ui.badge("已安装").success();
                        } else if partial {
                            ui.badge("未校验/不完整");
                        } else {
                            ui.badge("缺失").danger();
                        }
                        if is_final {
                            if ui
                                .button(if selected { "重新加载" } else { "设为定稿" })
                                .disabled(busy)
                                .clicked()
                            {
                                self.settings.engine.asr_model = entry.id.to_string();
                                self.settings
                                    .models
                                    .disabled_models
                                    .retain(|item| item != entry.id);
                                // The other final model goes back to enabled as well
                                // so switching is one click, never blocked by an old
                                // "closed" mark.
                                let other = AsrModel::from_id(entry.id).other();
                                self.settings
                                    .models
                                    .disabled_models
                                    .retain(|item| item != other.id());
                                self.apply_model_choice(format!(
                                    "定稿模型已切换为 {}，正在重新加载模型",
                                    entry.label
                                ));
                            }
                        } else if ui
                            .button(if off { "启用草稿" } else { "停用草稿" })
                            .disabled(busy)
                            .clicked()
                        {
                            self.settings.engine.asr_mode = if off {
                                "streaming".to_string()
                            } else {
                                "offline".to_string()
                            };
                            if !off {
                                if !self
                                    .settings
                                    .models
                                    .disabled_models
                                    .iter()
                                    .any(|item| item == "x-asr")
                                {
                                    self.settings
                                        .models
                                        .disabled_models
                                        .push("x-asr".to_string());
                                }
                            } else {
                                self.settings
                                    .models
                                    .disabled_models
                                    .retain(|item| item != "x-asr");
                            }
                            self.apply_model_choice(format!(
                                "{}，正在重新加载模型",
                                if off {
                                    "已启用 X-ASR 流式草稿"
                                } else {
                                    "已停用 X-ASR 流式草稿"
                                }
                            ));
                        }
                        if !installed {
                            let label = if partial {
                                format!("继续下载 {}", human_bytes(missing))
                            } else {
                                format!("下载 {}", human_bytes(missing))
                            };
                            if ui.button(label).disabled(busy).clicked() {
                                self.download_catalog_model(entry.id);
                            }
                        } else if ui.button("校验").disabled(busy).clicked() {
                            self.verify_models();
                        }
                        if (installed || partial) && ui.button("删除").danger().disabled(busy).clicked() {
                            pending_delete = Some(entry.id);
                            ui.open_dialog(format!("delete-model-{}", entry.id));
                        }
                    });
                    ui.text(entry.detail).muted().text_sm();
                    if active && self.downloading() {
                        ui.text("下载中……").muted();
                    }
                });
            }
            if let Some(problem) = &self.jobs.model_problem {
                ui.text(problem).text_color(Color::hex(0xF87171));
            }
        });
        if let Some(id) = pending_delete {
            let label = catalog_model(id).map(|entry| entry.label).unwrap_or(id);
            let confirmed = ui
                .alert_dialog(format!("delete-model-{id}"), format!("删除模型 {label}"))
                .description(format!(
                    "确定删除 {label} 的模型文件？删除后需要重新下载才能使用，已选中的模型会自动回退到另一个。"
                ))
                .confirm("删除")
                .danger()
                .confirmed();
            if confirmed {
                self.delete_catalog_model(id);
            }
        }

        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("模型目录与导入").text_sm();
            ui.field("模型目录")
                .description("留空用默认 %APPDATA%\\local-voice\\models")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.models.models_dir)
                        .placeholder("默认目录")
                        .changed()
                    {
                        self.mark_settings_dirty();
                    }
                });
            ui.field("导入目录")
                .description("按 sha256 匹配，可从 Cindy 的 voice-models 目录补齐声纹模型")
                .children(|ui| {
                    ui.text_input(&mut self.jobs.import_dir)
                        .placeholder("例如 %APPDATA%\\Cindy\\voice-models");
                });
            ui.row().gap(8).children(|ui| {
                if ui.button("从目录导入").disabled(busy).clicked() {
                    self.import_models();
                }
                if ui.button("检测模型").disabled(busy).clicked() {
                    self.verify_models();
                }
                if self.importing() {
                    ui.text("导入中……").muted();
                }
            });
        });
    }

    fn apply_model_choice(&mut self, message: String) {
        self.mark_settings_dirty();
        self.mark_engine_stale();
        self.status = message;
    }

    pub(super) fn delete_catalog_model(&mut self, id: &str) {
        let label = catalog_model(id).map(|entry| entry.label).unwrap_or(id);
        if self.runtime.recording || self.jobs.recorder.is_some() {
            if !self.jobs.pending_deletes.iter().any(|item| item == id) {
                self.jobs.pending_deletes.push(id.to_string());
            }
            if !self
                .settings
                .models
                .pending_deletes
                .iter()
                .any(|item| item == id)
            {
                self.settings.models.pending_deletes.push(id.to_string());
            }
            self.mark_settings_dirty();
            // Do not unload the model under the microphone: finish this
            // utterance with it, then flush deletes and switch to the
            // effective model as soon as the capture ends.
            self.mark_engine_stale();
            self.status = format!("正在录音，录完后将删除 {label} 并切换模型");
            return;
        }
        self.finish_delete_model(id);
    }

    fn finish_delete_model(&mut self, id: &str) -> bool {
        let label = catalog_model(id).map(|entry| entry.label).unwrap_or(id);
        match self.jobs.store.remove_model(id) {
            Ok(removed) => {
                self.jobs.pending_deletes.retain(|item| item != id);
                self.settings
                    .models
                    .pending_deletes
                    .retain(|item| item != id);
                self.mark_settings_dirty();
                self.refresh_models();
                self.jobs.model_problem = None;
                self.mark_engine_stale();
                self.status = format!("已删除 {label} 的 {} 个模型文件", removed.len());
                true
            }
            Err(error) => {
                self.jobs.model_problem = Some(format!("删除 {label} 失败：{error:#}"));
                false
            }
        }
    }

    /// Run deletions that were queued while a capture was still recording.
    /// Called from the update loop once recording has stopped, so unloading
    /// and reloading the fallback model happen after the utterance is done.
    pub(super) fn flush_pending_model_deletes(&mut self) {
        if self.runtime.recording || self.jobs.recorder.is_some() {
            return;
        }
        if self.jobs.pending_deletes.is_empty() {
            return;
        }
        let ids = std::mem::take(&mut self.jobs.pending_deletes);
        let mut all_ok = true;
        for id in ids {
            if !self.finish_delete_model(&id) {
                // Keep the failed delete queued (and still in settings) so a
                // later tick or a restart tries again.
                self.jobs.pending_deletes.push(id);
                all_ok = false;
            }
        }
        if all_ok {
            self.status = "模型已删除并切换回可用模型".to_string();
        }
    }
}
