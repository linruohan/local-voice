use super::{EngineKey, Settings};

impl Settings {
    pub fn engine_key(&self) -> EngineKey {
        let thresholds = self.gate_thresholds();
        EngineKey {
            device: self.device_name().unwrap_or_default(),
            language: self.language_hint().unwrap_or_default(),
            threads: self.engine.threads,
            use_voiceprint: self.engine.use_voiceprint,
            voiceprint: self
                .voiceprint()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            threshold_bits: thresholds.threshold.to_bits(),
            continue_bits: thresholds.continue_threshold.to_bits(),
            use_vad: self.engine.use_vad,
            live_preview: self.engine.live_preview,
            number_style: self.polish.number_style.clone(),
            join_letters: self.polish.join_letters.clone(),
            toggle_silence_ms: self.keys.toggle_silence_ms,
            trigger_mode: self.keys.trigger_mode.clone(),
            final_punctuation: self.polish.final_punctuation,
            join_spaced_uppercase: self.polish.join_spaced_uppercase,
            letter_words: self.polish.letter_words.clone(),
            hotword_score_bits: self.hotword_score().to_bits(),
            preroll_ms: self.keys.preroll_ms,
            letter_hotwords: self.engine.letter_hotwords,
            short_hold_ms: self.keys.short_hold_ms,
            tail_grace_ms: self.keys.tail_grace_ms,
            asr_mode: self.engine.asr_mode.clone(),
            asr_model: self.engine.asr_model.clone(),
            disabled_models: self.models.disabled_models.join(","),
            long_dictation: self.keys.long_dictation,
            pause_precompute: self.polish.pause_precompute,
            sound_clean: self.engine.sound_clean,
        }
    }

    /// Live drafts come from the streaming X-ASR model. Final text always
    /// comes from SenseVoice, in either mode.
    pub fn streaming(&self) -> bool {
        self.engine.asr_mode != "offline"
            && !self.models.disabled_models.iter().any(|id| id == "x-asr")
    }

    /// X-ASR only draws live drafts, long-dictation sentence splits and pause
    /// precompute. With all three off the session does not load the streaming
    /// model at all (and does not require its files).
    pub fn streaming_needed(&self) -> bool {
        self.streaming()
            && (self.engine.live_preview
                || self.keys.long_dictation
                || self.polish.pause_precompute)
    }

    /// Long dictation uses the same press-to-start, press-to-stop rhythm.
    pub fn toggle_like(&self) -> bool {
        self.keys.trigger_mode == "toggle" || self.keys.long_dictation
    }

    pub fn recording_indicator_opacity(&self) -> f32 {
        self.typing.recording_indicator_opacity.clamp(0.30, 1.00)
    }
}
