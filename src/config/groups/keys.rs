use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct KeySettings {
    pub hold_key: String,
    pub hold_to_talk: bool,
    pub trigger_mode: String,
    /// In toggle mode, stop after this many milliseconds of silence. 0 disables.
    pub toggle_silence_ms: u32,
    /// Selection-correction key. Empty disables it.
    pub correct_key: String,
    /// Dedicated key for spoken templates. Empty disables it.
    pub snippet_key: String,
    /// Keep this many milliseconds of microphone audio before the key press.
    /// 0 closes the microphone as soon as the utterance ends.
    pub preroll_ms: u32,
    /// Holds shorter than this collect a longer tail after release.
    pub short_hold_ms: u32,
    /// Maximum tail capture after a short hold.
    pub tail_grace_ms: u32,
    /// Manual-end dictation that splits internally on pauses and keeps PCM.
    pub long_dictation: bool,
}

impl Default for KeySettings {
    fn default() -> Self {
        Self {
            hold_key: "F8".to_string(),
            hold_to_talk: true,
            trigger_mode: "hold".to_string(),
            toggle_silence_ms: 0,
            correct_key: "F9".to_string(),
            snippet_key: String::new(),
            preroll_ms: 400,
            short_hold_ms: 1_500,
            tail_grace_ms: 800,
            long_dictation: false,
        }
    }
}
