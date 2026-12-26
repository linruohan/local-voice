use super::Settings;

/// Values that require rebuilding the dictation session. Compared as a
/// struct so a missed field cannot hide behind a format string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineKey {
    pub(crate) device: String,
    pub(crate) language: String,
    pub(crate) threads: i32,
    pub(crate) use_voiceprint: bool,
    pub(crate) voiceprint: String,
    pub(crate) threshold_bits: u32,
    pub(crate) continue_bits: u32,
    pub(crate) use_vad: bool,
    pub(crate) live_preview: bool,
    pub(crate) number_style: String,
    pub(crate) join_letters: String,
    pub(crate) toggle_silence_ms: u32,
    pub(crate) trigger_mode: String,
    pub(crate) final_punctuation: bool,
    pub(crate) join_spaced_uppercase: bool,
    pub(crate) letter_words: String,
    pub(crate) hotword_score_bits: u32,
    pub(crate) preroll_ms: u32,
    pub(crate) letter_hotwords: bool,
    pub(crate) short_hold_ms: u32,
    pub(crate) tail_grace_ms: u32,
    pub(crate) asr_mode: String,
    pub(crate) asr_model: String,
    pub(crate) disabled_models: String,
    pub(crate) long_dictation: bool,
    pub(crate) pause_precompute: bool,
    pub(crate) sound_clean: bool,
}

impl Default for EngineKey {
    fn default() -> Self {
        Settings::default().engine_key()
    }
}
