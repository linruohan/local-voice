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
    /// When true, dictation loads X-ASR only. When false, it loads SenseVoice only.
    pub streaming: bool,
    /// Split internally on pauses, keep the original PCM, and wait for a manual end.
    pub long_dictation: bool,
    /// Format the current draft during a mid-utterance pause.
    pub pause_precompute: bool,
    /// Use a longer decoder silence after release.
    pub conservative_tail: bool,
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
            conservative_tail: false,
        }
    }

    pub fn apply_settings(&mut self, settings: &crate::config::Settings) {
        self.polish = PolishOptions::load(&self.home, settings);
        self.hotword_score = settings.hotword_score();
        self.preroll_ms = settings.keys.preroll_ms;
        self.short_hold_ms = settings.keys.short_hold_ms;
        self.tail_grace_ms = settings.keys.tail_grace_ms;
        self.streaming = settings.streaming();
        self.long_dictation = settings.keys.long_dictation;
        self.pause_precompute = settings.polish.pause_precompute;
        self.conservative_tail = settings.polish.conservative_tail;
        self.auto_stop_silence_ms = if settings.keys.long_dictation {
            0
        } else if settings.keys.trigger_mode == "toggle" {
            settings.keys.toggle_silence_ms
        } else {
            0
        };
    }
}
