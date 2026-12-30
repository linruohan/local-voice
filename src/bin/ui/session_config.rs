use std::sync::{Arc, RwLock};

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn session_config(&self) -> local_voice::mic::SessionConfig {
        local_voice::mic::SessionConfig {
            home: self.home.clone(),
            models_dir: self.jobs.store.models_dir().to_path_buf(),
            lib_dir: self.jobs.lib_dir.clone(),
            device: self.settings.device_name(),
            language: self.settings.language_hint(),
            threads: self.settings.engine.threads.max(1),
            voiceprint: self.settings.voiceprint(),
            strictness: self.settings.gate_thresholds(),
            dictionary: Arc::new(RwLock::new(self.dictionary.clone())),
            use_vad: self.settings.engine.use_vad,
            live_preview: self.settings.engine.live_preview,
            polish: self.polish_options(),
            auto_stop_silence_ms: if self.settings.keys.long_dictation {
                0
            } else if self.settings.keys.trigger_mode == "toggle" {
                self.settings.keys.toggle_silence_ms
            } else {
                0
            },
            context_terms: Arc::new(RwLock::new(Vec::new())),
            hotword_score: self.settings.hotword_score(),
            preroll_ms: self.settings.keys.preroll_ms,
            short_hold_ms: self.settings.keys.short_hold_ms,
            tail_grace_ms: self.settings.keys.tail_grace_ms,
            streaming: self.settings.streaming_needed(),
            long_dictation: self.settings.keys.long_dictation,
            pause_precompute: self.settings.polish.pause_precompute,
            clean_sound: self.settings.engine.sound_clean,
            asr_model: self.settings.engine.asr_model.clone(),
            disabled_asr_models: self.settings.models.disabled_models.clone(),
        }
    }
}
