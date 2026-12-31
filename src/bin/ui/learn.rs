// ---- learn ----
use super::*;

use std::time::{Duration, Instant};

impl VoiceApp {
    pub fn rebuild_dictionary_rows(&mut self) {
        self.learn.dictionary_rows = self
            .dictionary
            .entries
            .iter()
            .map(|entry| {
                let mut parts = entry.variants.clone();
                for alias in &entry.aliases {
                    parts.push(format!("候选:{alias}"));
                }
                let variants = if parts.is_empty() {
                    "—".to_string()
                } else {
                    parts.join("，")
                };
                (entry.term.clone(), variants)
            })
            .collect();
    }

    pub(super) fn record_eval_cases(&self, outcome: &local_voice::dictionary::LearnOutcome) {
        if !self.settings.learn.save_eval_cases {
            return;
        }
        for change in &outcome.applied {
            let _ =
                local_voice::eval::append_eval_case(&self.home, &change.from, &change.to, false);
        }
        for change in &outcome.undone {
            let _ = local_voice::eval::append_eval_case(&self.home, &change.from, &change.to, true);
        }
    }

    pub(super) fn remember_recent(&mut self, text: &str) {
        let app = local_voice::field::foreground_app();
        if !self.learning_allowed(&app) {
            self.runtime.recent_said.clear();
            return;
        }
        let tail: String = text
            .chars()
            .rev()
            .take(60)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if tail.trim().is_empty() {
            return;
        }
        self.runtime
            .recent_said
            .retain(|(known, at, _)| known == &app && at.elapsed() < Duration::from_secs(300));
        self.runtime.recent_said.push((app, Instant::now(), tail));
        if self.runtime.recent_said.len() > 2 {
            let extra = self.runtime.recent_said.len() - 2;
            self.runtime.recent_said.drain(..extra);
        }
    }

    pub(super) fn learning_allowed(&self, app: &str) -> bool {
        self.dictionary.auto_learn && !app.trim().is_empty() && !self.settings.learn_skipped(app)
    }

    pub(super) fn recent_terms(&self, app: &str) -> Vec<String> {
        if !self.learning_allowed(app) {
            return Vec::new();
        }
        let mut nearby = String::new();
        for (known, at, text) in &self.runtime.recent_said {
            if known == app && at.elapsed() < Duration::from_secs(300) {
                nearby.push_str(text);
            }
        }
        local_voice::field::context_terms(&nearby, &self.dictionary.hotword_terms(), 8)
    }

    /// After a learn pass, follow the raw recognition again until the next
    /// manual edit.
    pub(super) fn sync_corrected_to_last(&mut self) {
        self.runtime.corrected = self.runtime.last.clone();
        self.runtime.corrected_mirror = self.runtime.corrected.clone();
        self.runtime.corrected_dirty = false;
    }
}

// ---- learn_save ----
use local_voice::dictionary::Dictionary;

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

// ---- watch ----

impl VoiceApp {
    fn field_composing(hwnd: isize) -> bool {
        local_voice::field::ime_composing(hwnd).unwrap_or(true)
    }

    pub(super) fn poll_field_edit(&mut self) {
        if let Some((armed_at, hwnd, spoken)) = self.runtime.watch_arm.clone() {
            if Self::field_composing(hwnd) {
                return;
            }
            if armed_at.elapsed() >= FIELD_SETTLE {
                self.runtime.watch_arm = None;
                if let Some(before) = local_voice::field::native_text(hwnd) {
                    if let Some(print) = local_voice::field::SpanPrint::capture(&before, &spoken) {
                        self.runtime.field_watch = Some(FieldWatch {
                            until: Instant::now() + FIELD_WATCH,
                            hwnd,
                            before,
                            spoken,
                            print,
                            stable: local_voice::field::StableEdit::default(),
                        });
                    } else {
                        self.stop_field_watch_pulse();
                    }
                } else {
                    self.stop_field_watch_pulse();
                }
            }
        }
        let Some(watch) = self.runtime.field_watch.as_mut() else {
            return;
        };
        if Instant::now() >= watch.until {
            self.runtime.field_watch = None;
            self.stop_field_watch_pulse();
            return;
        }
        if Self::field_composing(watch.hwnd) {
            watch.stable = local_voice::field::StableEdit::default();
            return;
        }
        let Some(after) = local_voice::field::native_text(watch.hwnd) else {
            self.runtime.field_watch = None;
            self.stop_field_watch_pulse();
            return;
        };
        if !watch.stable.ready(&watch.before, &after, Instant::now()) {
            return;
        }
        let spoken = watch.spoken.clone();
        let Some(edited) = watch.print.extract(&after) else {
            watch.stable = local_voice::field::StableEdit::default();
            return;
        };
        self.runtime.field_watch = None;
        self.stop_field_watch_pulse();
        let app = local_voice::field::foreground_app();
        if !self.learning_allowed(&app) {
            return;
        }
        let outcome = self
            .dictionary
            .learn_hotword_evidence_in(&spoken, &edited, &app);
        self.record_eval_cases(&outcome);
        if !outcome.applied.is_empty() || !outcome.pending.is_empty() || !outcome.undone.is_empty()
        {
            self.save_dictionary();
        }
        if !outcome.undone.is_empty() {
            self.status = format!("已撤销 {}", summarize_changes(&outcome.undone));
        } else if !outcome.applied.is_empty() {
            self.status = format!("已确认并生效 {}", summarize_changes(&outcome.applied));
        } else {
            self.status = "已记下这次改字的热词证据".to_string();
        }
    }
}

// ---- watch_learn ----

impl VoiceApp {
    /// Auto-learn: once the user has left the correction box alone for a
    /// moment, write the accepted differences into the dictionary. A button
    /// for the same action still exists; this just removes the need to click
    /// it. Classified feedback matches the manual flow.
    pub(super) fn poll_auto_learn(&mut self) {
        if !self.dictionary.auto_learn
            || !self.runtime.corrected_dirty
            || self.runtime.last.is_empty()
        {
            return;
        }
        if self
            .settings
            .learn_skipped(&local_voice::field::foreground_app())
        {
            return;
        }
        let Some(edited_at) = self.learn.last_edit else {
            return;
        };
        if edited_at.elapsed() < AUTO_LEARN_DELAY {
            return;
        }
        let outcome = self
            .dictionary
            .learn_outcome(&self.runtime.last, &self.runtime.corrected);
        self.record_eval_cases(&outcome);
        if !outcome.applied.is_empty() || !outcome.pending.is_empty() || !outcome.undone.is_empty()
        {
            self.save_dictionary();
        }
        if !outcome.applied.is_empty() {
            self.status = format!("已确认并生效 {}", summarize_changes(&outcome.applied));
            self.sync_corrected_to_last();
        } else if !outcome.undone.is_empty() {
            self.status = format!("已撤销 {}", summarize_changes(&outcome.undone));
            self.sync_corrected_to_last();
        } else if !outcome.pending.is_empty() {
            self.status = format!(
                "已记下候选 {}，再改一次才会生效",
                summarize_changes(&outcome.pending)
            );
            self.sync_corrected_to_last();
        } else if !outcome.known.is_empty() {
            self.status = format!(
                "这处差别词库已经记过了：{}",
                summarize_changes(&outcome.known)
            );
            self.sync_corrected_to_last();
        } else {
            // Nothing learnable (punctuation-only edits, for example); sync
            // quietly instead of nagging.
            self.sync_corrected_to_last();
        }
    }
}

// ---- counts ----

impl VoiceApp {
    pub fn rebuild_device_options(&mut self) {
        self.device_options = std::iter::once(("".to_string(), "系统默认".to_string()))
            .chain(self.devices.iter().map(|name| (name.clone(), name.clone())))
            .collect();
    }

    pub(super) fn refresh_models(&mut self) {
        self.jobs.models = self
            .jobs
            .store
            .statuses()
            .into_iter()
            .map(|(asset, installed)| (asset.file, installed, self.jobs.store.is_present(asset)))
            .collect();
    }

    pub(super) fn missing_models(&self) -> usize {
        self.jobs
            .models
            .iter()
            .filter(|(file, installed, present)| {
                !*installed && !*present && self.model_required(file)
            })
            .count()
    }

    pub(super) fn unverified_models(&self) -> usize {
        self.jobs
            .models
            .iter()
            .filter(|(file, installed, present)| {
                !*installed && *present && self.model_required(file)
            })
            .count()
    }

    pub(super) fn model_required(&self, file: &str) -> bool {
        let effective = local_voice::models::AsrModel::effective(
            &self.jobs.store,
            &self.settings.engine.asr_model,
            &self.settings.models.disabled_models,
        );
        let model = effective
            .map(|item| item.id().to_string())
            .unwrap_or_else(|| self.settings.engine.asr_model.clone());
        local_voice::models::Store::required_for_dictation_with(
            self.settings.engine.use_voiceprint,
            self.settings.streaming_needed(),
            &model,
        )
        .any(|asset| asset.file == file)
    }

    pub(super) fn mark_settings_dirty(&mut self) {
        self.saved = false;
        self.runtime.polish_dirty = true;
    }
}

// ---- snippets ----
use cpui::Ui;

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
