use serde::{Deserialize, Serialize};

use crate::pipeline::default_threads;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineSettings {
    pub language: String,
    pub threads: i32,
    pub use_vad: bool,
    pub use_voiceprint: bool,
    pub voiceprint_path: String,
    pub strictness: String,
    pub device: String,
    pub wav_path: String,
    /// Show a live draft while the key is held. Off skips preview decoding.
    pub live_preview: bool,
    /// Seconds of idle time before the engine is unloaded. 0 keeps it resident.
    pub idle_unload_seconds: u32,
    /// Streaming hotword boost. 1.5 is the usual value.
    pub hotword_score: f32,
    /// Offer glossary abbreviations to the streaming decoder.
    pub letter_hotwords: bool,
    /// `streaming` draws live drafts with X-ASR and finalizes with SenseVoice.
    /// `offline` uses SenseVoice only.
    pub asr_mode: String,
    /// Sound processing before recognition: an 80 Hz high-pass filter, a speech
    /// level stage toward 鈭?3 dBFS and a 鈭? dBFS peak limiter.
    pub sound_clean: bool,
    /// Final offline ASR model: "sensevoice" (default) or "qwen3-0.6b".
    pub asr_model: String,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            language: "auto".to_string(),
            threads: default_threads(),
            use_vad: true,
            use_voiceprint: false,
            voiceprint_path: String::new(),
            strictness: "standard".to_string(),
            device: String::new(),
            wav_path: String::new(),
            live_preview: true,
            idle_unload_seconds: 180,
            hotword_score: 1.5,
            letter_hotwords: true,
            asr_mode: "streaming".to_string(),
            sound_clean: true,
            asr_model: "sensevoice".to_string(),
        }
    }
}
