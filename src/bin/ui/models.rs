// ---- models ----
use super::*;

use cpui::{Color, Ui};
use local_voice::models::{catalog_bytes, catalog_model, AsrModel};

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

// ---- jobs ----
use std::path::PathBuf;
use std::sync::mpsc;

use local_voice::models::Store;

impl VoiceApp {
    pub(super) fn downloading(&self) -> bool {
        self.jobs.job == BackgroundJob::Download
    }

    pub(super) fn importing(&self) -> bool {
        self.jobs.job == BackgroundJob::Import
    }

    pub(super) fn verifying(&self) -> bool {
        self.jobs.job == BackgroundJob::Verify
    }

    pub(super) fn enrolling(&self) -> bool {
        self.jobs.job == BackgroundJob::Enroll
    }

    pub(super) fn capturing(&self) -> bool {
        self.jobs.job == BackgroundJob::Capture
    }

    pub(super) fn cancel_key_capture(&mut self) {
        self.clear_job(BackgroundJob::Capture);
        self.jobs.capture_rx = None;
    }

    pub(super) fn set_job(&mut self, job: BackgroundJob) {
        self.jobs.job = job;
    }

    pub(super) fn clear_job(&mut self, job: BackgroundJob) {
        if self.jobs.job == job {
            self.jobs.job = BackgroundJob::Idle;
        }
    }

    pub(super) fn import_models(&mut self) {
        if self.jobs.job != BackgroundJob::Idle {
            return;
        }
        let source = PathBuf::from(self.jobs.import_dir.trim());
        if source.as_os_str().is_empty() {
            self.status = "先填写要导入的目录".to_string();
            return;
        }
        let store = Store::with_models_dir(
            self.home.clone(),
            self.jobs.store.models_dir().to_path_buf(),
        );
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        self.set_job(BackgroundJob::Import);
        self.jobs.import_rx = Some(receiver);
        self.status = "正在导入模型…".to_string();
        std::thread::spawn(move || {
            let result = store
                .import_dir(&source)
                .map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }
}

// ---- jobs_download ----

impl VoiceApp {
    /// Download one catalogue entry (a single ASR model, X-ASR, or VAD),
    /// mirror fallback handled in Store::download_model.
    pub(super) fn download_catalog_model(&mut self, id: &str) {
        if self.jobs.job != BackgroundJob::Idle {
            return;
        }
        let store = Store::with_models_dir(
            self.home.clone(),
            self.jobs.store.models_dir().to_path_buf(),
        );
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let sender2 = sender.clone();
        self.set_job(BackgroundJob::Download);
        self.jobs.download_rx = Some(receiver);
        self.jobs.download_target = Some(id.to_string());
        self.jobs.model_problem = None;
        self.status = format!("正在准备下载 {id}……");
        let id_owned = id.to_string();
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let result = store.download_model(&id_owned, |file, done, total| {
                let elapsed = started.elapsed().as_secs_f64().max(0.1);
                let speed = done as f64 / 1_048_576.0 / elapsed;
                let message = if total > 0 {
                    let percent = done as f64 * 100.0 / total as f64;
                    format!(
                        "下载 {file} {percent:.0}%（{:.1}/{:.1} MB，{speed:.1} MB/s）",
                        done as f64 / 1_048_576.0,
                        total as f64 / 1_048_576.0
                    )
                } else {
                    format!(
                        "下载 {file} {:.1} MB（{speed:.1} MB/s）",
                        done as f64 / 1_048_576.0
                    )
                };
                let _ = sender2.send(message);
                if let Some(waker) = &waker {
                    waker.wake();
                }
            });
            match result {
                Ok(_) => {
                    let _ = sender.send("done".to_string());
                }
                Err(error) => {
                    let _ = sender.send(format!("error: {error:#}"));
                }
            }
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }
}

// ---- job_download ----
use local_voice::models::{asset, Role};

impl VoiceApp {
    pub(super) fn poll_download_job(&mut self) {
        if let Some(receiver) = &self.jobs.download_rx {
            let mut lines = Vec::new();
            while let Ok(line) = receiver.try_recv() {
                lines.push(line);
            }
            for line in lines {
                if line == "done" {
                    self.clear_job(BackgroundJob::Download);
                    self.jobs.download_rx = None;
                    self.jobs.download_target = None;
                    self.refresh_models();
                    self.mark_engine_stale();
                    self.jobs.model_problem = None;
                    let need_speaker = self.settings.engine.use_voiceprint;
                    let speaker_missing = !self.jobs.store.is_installed(asset(Role::Speaker));
                    self.status = if !need_speaker && speaker_missing {
                        "听写模型已就绪；声纹模型仍需导入".to_string()
                    } else {
                        "模型已就绪".to_string()
                    };
                } else if let Some(message) = line.strip_prefix("error: ") {
                    self.clear_job(BackgroundJob::Download);
                    self.jobs.download_rx = None;
                    self.jobs.download_target = None;
                    self.jobs.model_problem = Some(format!("模型下载失败：{message}"));
                    self.status = "模型下载失败".to_string();
                } else {
                    self.status = line;
                }
            }
        }
    }
}

// ---- job_enroll ----

impl VoiceApp {
    pub(super) fn poll_enroll_job(&mut self) {
        if let Some(receiver) = &self.jobs.enroll_rx {
            let mut messages = Vec::new();
            while let Ok(message) = receiver.try_recv() {
                messages.push(message);
            }
            for message in messages {
                self.clear_job(BackgroundJob::Enroll);
                self.jobs.enroll_rx = None;
                match message {
                    EnrollMsg::Done(path, dim, clips) => {
                        self.settings.engine.voiceprint_path = path.display().to_string();
                        self.settings.engine.use_voiceprint = true;
                        self.mark_settings_dirty();
                        self.jobs.clips = [None, None, None];
                        self.status = format!("声纹已保存（{dim} 维，{clips} 段）");
                    }
                    EnrollMsg::Failed(error) => {
                        self.status = format!("声纹生成失败：{error}");
                    }
                }
            }
        }
    }
}

// ---- jobpoll ----

impl VoiceApp {
    pub(super) fn poll_background(&mut self) {
        if let Some(receiver) = &self.jobs.import_rx {
            let mut result = None;
            while let Ok(value) = receiver.try_recv() {
                result = Some(value);
            }
            if let Some(result) = result {
                self.clear_job(BackgroundJob::Import);
                self.jobs.import_rx = None;
                self.refresh_models();
                self.mark_engine_stale();
                match result {
                    Ok(imported) => {
                        self.jobs.model_problem = None;
                        self.status = if imported.is_empty() {
                            "没有导入到匹配的模型".to_string()
                        } else {
                            format!("已导入 {} 个模型", imported.len())
                        };
                    }
                    Err(error) => {
                        self.jobs.model_problem = Some(format!("模型导入失败：{error}"));
                        self.status = "模型导入失败".to_string();
                    }
                }
            }
        }

        self.poll_download_job();

        if let Some(receiver) = &self.jobs.capture_rx {
            let mut result = None;
            while let Ok(value) = receiver.try_recv() {
                result = Some(value);
            }
            if let Some(result) = result {
                self.clear_job(BackgroundJob::Capture);
                self.jobs.capture_rx = None;
                match result {
                    Ok(label) => {
                        match self.jobs.capture_target {
                            CaptureTarget::Hold => self.settings.keys.hold_key = label.clone(),
                            CaptureTarget::Correct => {
                                self.settings.keys.correct_key = label.clone()
                            }
                            CaptureTarget::Snippet => {
                                self.settings.keys.snippet_key = label.clone()
                            }
                        }
                        self.mark_settings_dirty();
                        self.reset_hotkey();
                        self.status = format!("按键改为 {label}");
                    }
                    Err(error) => {
                        self.status = format!("按键捕获失败：{error}");
                    }
                }
            }
        }

        if let Some(receiver) = &self.typing.type_rx {
            let mut results = Vec::new();
            while let Ok(result) = receiver.try_recv() {
                results.push(result);
            }
            for result in results {
                if let Err(error) = result {
                    log_line(&self.home, &format!("typing failed: {error}"));
                    self.typing.live_type_ok = false;
                    self.status = format!("无法输入到光标：{error}");
                }
            }
        }

        if let Some(receiver) = &self.jobs.verify_rx {
            let mut result = None;
            while let Ok(value) = receiver.try_recv() {
                result = Some(value);
            }
            if let Some(result) = result {
                self.apply_verify_result(result);
            }
        }

        self.poll_enroll_job();
    }
}

// ---- verify ----

impl VoiceApp {
    pub(super) fn maybe_verify_unmarked(&mut self) {
        if self.jobs.auto_verified
            || self.verifying()
            || self.downloading()
            || self.importing()
            || self.waker.is_none()
        {
            return;
        }
        self.jobs.auto_verified = true;
        if self.jobs.store.needs_verify() {
            self.verify_models();
        }
    }

    pub(super) fn verify_models(&mut self) {
        if self.verifying() {
            return;
        }
        if self.jobs.job != BackgroundJob::Idle {
            self.status = "请先等当前任务完成".to_string();
            return;
        }
        let store = self.jobs.store.clone();
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        self.set_job(BackgroundJob::Verify);
        self.jobs.verify_rx = Some(receiver);
        self.status = "正在检测模型…".to_string();
        std::thread::spawn(move || {
            let result = store.verify().map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    pub(super) fn apply_verify_result(&mut self, result: Result<Vec<(String, bool)>, String>) {
        self.clear_job(BackgroundJob::Verify);
        self.jobs.verify_rx = None;
        match result {
            Ok(results) => {
                let need_speaker = self.settings.engine.use_voiceprint;
                let streaming = self.settings.streaming_needed();
                // Judge against the final model that will actually run
                // (including the automatic fallback), not always SenseVoice.
                let effective = local_voice::models::AsrModel::effective(
                    &self.jobs.store,
                    &self.settings.engine.asr_model,
                    &self.settings.models.disabled_models,
                );
                let model = effective
                    .map(|item| item.id().to_string())
                    .unwrap_or_else(|| self.settings.engine.asr_model.clone());
                let bad: Vec<String> = results
                    .iter()
                    .filter(|(file, ok)| {
                        !ok && Store::required_for_dictation_with(need_speaker, streaming, &model)
                            .any(|asset| asset.file == file)
                    })
                    .map(|(file, _)| file.clone())
                    .collect();
                let speaker_missing = results.iter().any(|(file, ok)| {
                    !ok && file
                        == local_voice::models::asset(local_voice::models::Role::Speaker).file
                });
                if bad.is_empty() {
                    self.jobs.model_problem = None;
                    self.status = if speaker_missing {
                        "听写模型检测通过；声纹模型仍需导入".to_string()
                    } else {
                        "模型检测通过".to_string()
                    };
                } else {
                    self.jobs.model_problem =
                        Some(format!("模型不完整或校验失败：{}", bad.join("，")));
                    self.status = "模型检测失败".to_string();
                }
            }
            Err(error) => {
                self.jobs.model_problem = Some(format!("模型检测失败：{error}"));
                self.status = "模型检测失败".to_string();
            }
        }
        self.refresh_models();
    }
}

// ---- enroll ----
use local_voice::audio::TARGET_RATE;

impl VoiceApp {
    pub(super) fn finish_enroll_recording(&mut self) {
        let Some(index) = self.jobs.enroll_slot.take() else {
            if let Some(mut recorder) = self.jobs.recorder.take() {
                let _ = recorder.stop();
            }
            return;
        };
        let Some(mut recorder) = self.jobs.recorder.take() else {
            return;
        };
        match recorder.stop() {
            Ok(samples) => {
                let seconds = samples.len() as f32 / TARGET_RATE as f32;
                if seconds < 2.0 {
                    self.status = "这段太短，至少 2 秒".to_string();
                } else {
                    self.jobs.clips[index] = Some(samples);
                    self.status = "这段已录好".to_string();
                }
            }
            Err(error) => self.status = format!("录制失败：{error}"),
        }
    }

    pub(super) fn poll_enroll_recorder(&mut self) {
        if self
            .jobs
            .recorder
            .as_ref()
            .is_some_and(local_voice::enroll::Recorder::is_finished)
        {
            self.finish_enroll_recording();
        }
    }

    pub(super) fn enrollment_clips(&self) -> Option<Vec<Vec<f32>>> {
        let mut clips = Vec::with_capacity(3);
        for clip in &self.jobs.clips {
            clips.push(clip.clone()?);
        }
        Some(clips)
    }

    pub(super) fn recorded_clip_count(&self) -> usize {
        self.jobs.clips.iter().filter(|clip| clip.is_some()).count()
    }
}

// ---- enroll_build ----

use local_voice::enroll;

impl VoiceApp {
    pub(super) fn start_enrollment(&mut self) {
        if self.enrolling() {
            return;
        }
        if self.runtime.recording {
            self.status = "请先结束当前听写再生成声纹".to_string();
            return;
        }
        if self.jobs.recorder.is_some() {
            self.status = "请先结束声纹录音".to_string();
            return;
        }
        if self.jobs.job != BackgroundJob::Idle {
            self.status = "请先等当前任务完成".to_string();
            return;
        }
        let Some(clips) = self.enrollment_clips() else {
            self.status = "先录 3 段".to_string();
            return;
        };
        if !self.jobs.store.is_installed(asset(Role::Vad))
            || !self.jobs.store.is_installed(asset(Role::Speaker))
        {
            self.status = "生成声纹需要 VAD 和声纹模型".to_string();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let store = Store::with_models_dir(
            self.home.clone(),
            self.jobs.store.models_dir().to_path_buf(),
        );
        let lib_dir = self.jobs.lib_dir.clone();
        let output = PathBuf::from(self.settings.engine.voiceprint_path.trim());
        let output = if output.as_os_str().is_empty() {
            self.home.join("voiceprint.json")
        } else {
            output
        };
        self.set_job(BackgroundJob::Enroll);
        self.jobs.enroll_rx = Some(receiver);
        self.status = "正在生成声纹…".to_string();
        // Reuse a live dictation session when one is already running.
        // Otherwise load only VAD and the speaker model; enrollment does not
        // need ASR, and it must not depend on an existing voiceprint file.
        let session = self
            .runtime
            .session
            .clone()
            .filter(|session| !session.is_finished());

        std::thread::spawn(move || {
            let built = if let Some(session) = session {
                session
                    .build_voiceprint(clips)
                    .map(|voiceprint| (voiceprint.dim, voiceprint.clips, voiceprint))
            } else {
                enroll::build_voiceprint(&store, lib_dir.as_deref(), &clips).map(|result| {
                    (
                        result.voiceprint.dim,
                        result.voiceprint.clips,
                        result.voiceprint,
                    )
                })
            };
            let message = match built {
                Ok((dim, clip_count, voiceprint)) => match voiceprint.save(&output) {
                    Ok(()) => EnrollMsg::Done(output, dim, clip_count),
                    Err(error) => EnrollMsg::Failed(format!("{error:#}")),
                },
                Err(error) => EnrollMsg::Failed(format!("{error:#}")),
            };
            let _ = sender.send(message);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }
}

// ---- voiceprint ----

impl VoiceApp {
    pub(super) fn section_voiceprint(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("声纹门控").text_sm();
            ui.text("请用平常的语气朗读下面 3 段文字。每段最多录音 30 秒，读完点「结束录音」。请在平时使用语音输入的地方录制，避免其他人同时说话。")
                .muted();
            if ui
                .switch(&mut self.settings.engine.use_voiceprint, "启用声纹门控")
                .changed()
            {
                self.mark_settings_dirty();
            }
            ui.field("严格度")
                .description("宽松更容易通过，严格更不容易被其他人触发")
                .children(|ui| {
                    let changed = ui.segmented(&mut self.settings.engine.strictness).children(|group| {
                        group.item("relaxed".to_string(), "宽松");
                        group.item("standard".to_string(), "标准");
                        group.item("strict".to_string(), "严格");
                    });
                    if changed {
                        self.mark_settings_dirty();
                    }
                });
            ui.text("录音设备与识别页共用当前麦克风设置。").muted();
            ui.field("声纹文件")
                .description("默认保存在程序数据目录，可改成任意路径")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.engine.voiceprint_path)
                        .placeholder("voiceprint.json")
                        .changed()
                    {
                        self.mark_settings_dirty();
                    }
                });
        });

        self.section_voiceprint_record(ui);
    }
}

// ---- voiceprint_record ----
use local_voice::enroll::Recorder;

impl VoiceApp {
    pub(super) fn section_voiceprint_record(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("朗读录音").text_sm();
            for (index, &passage) in PASSAGES.iter().enumerate() {
                ui.card().p(12).gap(6).w_fill().children(|ui| {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(format!("第 {} / 3 段", index + 1));
                        if let Some(clip) = self.jobs.clips[index].as_ref() {
                            let seconds = clip.len() as f32 / TARGET_RATE as f32;
                            ui.text(format!("已录好 {seconds:.1} 秒")).muted();
                            ui.spacer();
                            if ui
                                .button("重录")
                                .small()
                                .disabled(self.jobs.recorder.is_some() || self.enrolling())
                                .clicked()
                            {
                                self.jobs.clips[index] = None;
                            }
                        } else {
                            ui.spacer();
                            let busy = self.jobs.recorder.is_some();
                            if self.jobs.recorder.is_some() && self.jobs.enroll_slot == Some(index)
                            {
                                if let Some(recorder) = &self.jobs.recorder {
                                    ui.text(format!("已录 {:.1} 秒", recorder.recorded_seconds()))
                                        .muted();
                                }
                                if ui.button("结束录音").primary().clicked() {
                                    self.finish_enroll_recording();
                                }
                            } else if !busy
                                && !self.runtime.recording
                                && !self.enrolling()
                                && ui.button("开始朗读").clicked()
                            {
                                match Recorder::start(self.settings.device_name().as_deref(), 30.0)
                                {
                                    Ok(recorder) => {
                                        self.jobs.recorder = Some(recorder);
                                        self.jobs.enroll_slot = Some(index);
                                        self.status = "正在录音，读完后点「结束录音」".to_string();
                                    }
                                    Err(error) => self.status = format!("无法录音：{error}"),
                                }
                            } else if busy {
                                ui.text("先完成上一段").muted();
                            } else if self.runtime.recording {
                                ui.text("先结束当前听写").muted();
                            }
                        }
                    });
                    ui.text(passage).muted();
                });
            }

            ui.row().gap(8).children(|ui| {
                let ready = self.recorded_clip_count() == 3
                    && !self.enrolling()
                    && !self.runtime.recording
                    && !self.downloading()
                    && !self.importing()
                    && !self.verifying();
                if ui
                    .button("生成并保存声纹")
                    .primary()
                    .disabled(!ready)
                    .clicked()
                {
                    self.start_enrollment();
                }
                if ui
                    .button("清空录制")
                    .disabled(self.recorded_clip_count() == 0 && self.jobs.recorder.is_none())
                    .clicked()
                {
                    if let Some(mut recorder) = self.jobs.recorder.take() {
                        let _ = recorder.stop();
                    }
                    self.jobs.enroll_slot = None;
                    self.jobs.clips = [None, None, None];
                    self.status = "已清空录制".to_string();
                }
                if self.enrolling() {
                    ui.text("正在生成…").muted();
                }
            });
        });
    }
}
