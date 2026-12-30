use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use crate::dictionary::Dictionary;
use crate::gate::GateThresholds;
use crate::pipeline::default_threads;
use crate::rewrite::PolishOptions;

use super::SharedDictionary;

#[derive(Clone)]
pub struct SessionConfig {
    pub home: PathBuf,
    pub lib_dir: Option<PathBuf>,
    pub device: Option<String>,
    pub language: Option<String>,
    pub threads: i32,
    pub voiceprint: Option<PathBuf>,
    pub strictness: GateThresholds,
    pub dictionary: SharedDictionary,
    pub models_dir: PathBuf,
    pub use_vad: bool,
    pub live_preview: bool,
    pub polish: PolishOptions,
    /// Toggle-mode auto stop after this much trailing silence. 0 disables.
    pub auto_stop_silence_ms: u32,
    /// Terms picked from the focused field for this utterance.
    pub context_terms: Arc<RwLock<Vec<String>>>,
    /// Streaming hotword boost.
    pub hotword_score: f32,
    /// Milliseconds of warm-microphone audio kept before the key press.
    pub preroll_ms: u32,
    pub short_hold_ms: u32,
    pub tail_grace_ms: u32,
    /// Whether dictation loads the X-ASR streaming model. Only true when the
    /// mode wants drafts and something actually reads them: the live preview,
    /// long-dictation sentence splits or pause precompute.
    pub streaming: bool,
    /// Split internally on pauses, keep the original PCM, and wait for a manual end.
    pub long_dictation: bool,
    /// Format the current draft during a mid-utterance pause.
    pub pause_precompute: bool,
    /// Sound processing before recognition: high-pass, level, limiter.
    pub clean_sound: bool,
    /// Final offline ASR model: "sensevoice" (default) or "qwen3-0.6b".
    pub asr_model: String,
    /// Models turned off in settings; the engine skips them and falls back.
    pub disabled_asr_models: Vec<String>,
}

impl SessionConfig {
    pub fn new(home: PathBuf) -> Self {
        let models_dir = home.join("models");
        Self {
            home,
            lib_dir: None,
            device: None,
            language: None,
            threads: default_threads(),
            voiceprint: None,
            strictness: GateThresholds {
                threshold: 0.5,
                continue_threshold: 0.4,
            },
            dictionary: Arc::new(RwLock::new(Dictionary::default())),
            models_dir,
            use_vad: true,
            live_preview: true,
            polish: PolishOptions::default(),
            auto_stop_silence_ms: 0,
            context_terms: Arc::new(RwLock::new(Vec::new())),
            hotword_score: 1.5,
            preroll_ms: 400,
            short_hold_ms: 1_500,
            tail_grace_ms: 800,
            streaming: true,
            long_dictation: false,
            pause_precompute: false,
            clean_sound: true,
            asr_model: "sensevoice".to_string(),
            disabled_asr_models: Vec::new(),
        }
    }

    pub fn apply_settings(&mut self, settings: &crate::config::Settings) {
        self.polish = PolishOptions::load(&self.home, settings);
        self.hotword_score = settings.hotword_score();
        self.preroll_ms = settings.keys.preroll_ms;
        self.short_hold_ms = settings.keys.short_hold_ms;
        self.tail_grace_ms = settings.keys.tail_grace_ms;
        self.streaming = settings.streaming_needed();
        self.long_dictation = settings.keys.long_dictation;
        self.pause_precompute = settings.polish.pause_precompute;
        self.clean_sound = settings.engine.sound_clean;
        self.asr_model = settings.engine.asr_model.clone();
        self.disabled_asr_models = settings.models.disabled_models.clone();
        self.auto_stop_silence_ms = if settings.keys.long_dictation {
            0
        } else if settings.keys.trigger_mode == "toggle" {
            settings.keys.toggle_silence_ms
        } else {
            0
        };
    }
}
