use super::VoiceApp;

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
