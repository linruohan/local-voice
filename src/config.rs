use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::gate::{thresholds, GateThresholds};
use crate::pipeline::default_threads;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    pub threads: i32,
    pub use_vad: bool,
    pub use_voiceprint: bool,
    pub voiceprint_path: String,
    pub strictness: String,
    pub device: String,
    pub wav_path: String,
    pub hold_key: String,
    pub hold_to_talk: bool,
    pub trigger_mode: String,
    pub type_at_cursor: bool,
    pub models_dir: String,
    /// Show a live draft while the key is held. Off skips preview decoding.
    pub live_preview: bool,
    /// Seconds of idle time before the engine is unloaded. 0 keeps it resident.
    pub idle_unload_seconds: u32,
    /// `off`, `arabic` or `math`. Streaming drafts arrive as Chinese numerals.
    pub number_style: String,
    /// `off`, `known` or `always`. Joins `H T M L` into glossary spellings.
    pub join_letters: String,
    /// In toggle mode, stop after this many milliseconds of silence. 0 disables.
    pub toggle_silence_ms: u32,
    /// Selection-correction key. Empty disables it.
    pub correct_key: String,
    /// Dedicated key for spoken templates. Empty disables it.
    pub snippet_key: String,
    /// Add a Chinese full stop when a finished sentence ends on a Han character.
    pub final_punctuation: bool,
    /// Prefer dictionary terms that already appear near the caret.
    pub context_hotwords: bool,
    /// Also join leftover spaced capitals such as `X Y Z`.
    pub join_spaced_uppercase: bool,
    /// Extra abbreviations, comma separated, used by letter joining and hotwords.
    pub letter_words: String,
    /// Streaming hotword boost. 1.5 is the usual value.
    pub hotword_score: f32,
    /// Keep this many milliseconds of microphone audio before the key press.
    /// 0 closes the microphone as soon as the utterance ends.
    pub preroll_ms: u32,
    /// Offer glossary abbreviations to the streaming decoder.
    pub letter_hotwords: bool,
    /// When a control does not expose its selection, copy it temporarily.
    pub selection_clipboard: bool,
    /// Holds shorter than this collect a longer tail after release.
    pub short_hold_ms: u32,
    /// Maximum tail capture after a short hold.
    pub tail_grace_ms: u32,
    /// Show the microphone badge beside the cursor while recording.
    pub recording_indicator: bool,
    /// Opacity of the recording badge, from 0.30 to 1.00.
    pub recording_indicator_opacity: f32,
    /// Drop isolated spoken fillers on the finished sentence.
    pub remove_fillers: bool,
    /// Drop a short value the speaker explicitly takes back.
    pub speech_repair: bool,
    /// Ctrl+Alt+F5/F6/F7 act on the selected short word.
    pub word_shortcuts: bool,
    /// Ctrl+Alt+F8 corrects the last native sentence when a tail candidate exists.
    pub correction_shortcut: bool,
    /// `streaming` uses X-ASR only. `offline` uses SenseVoice only.
    pub asr_mode: String,
    /// Manual-end dictation that splits internally on pauses and keeps PCM.
    pub long_dictation: bool,
    /// Format the current draft during a mid-utterance pause. Off by default.
    pub pause_precompute: bool,
    /// Append accepted correction pairs to eval_cases.jsonl. Off by default.
    pub save_eval_cases: bool,
    /// Comma-separated process names where learning stays off, such as `keepass.exe`.
    pub learn_skip_apps: String,
    /// Feed a longer decoder silence after release when the last syllable is unstable.
    pub conservative_tail: bool,
}

impl Default for Settings {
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
            hold_key: "F8".to_string(),
            hold_to_talk: true,
            trigger_mode: "hold".to_string(),
            type_at_cursor: true,
            models_dir: String::new(),
            live_preview: true,
            idle_unload_seconds: 180,
            number_style: "math".to_string(),
            join_letters: "known".to_string(),
            toggle_silence_ms: 0,
            correct_key: "F9".to_string(),
            snippet_key: String::new(),
            final_punctuation: true,
            context_hotwords: true,
            join_spaced_uppercase: false,
            letter_words: String::new(),
            hotword_score: 1.5,
            preroll_ms: 400,
            letter_hotwords: true,
            selection_clipboard: true,
            short_hold_ms: 1_500,
            tail_grace_ms: 800,
            recording_indicator: true,
            recording_indicator_opacity: 0.70,
            remove_fillers: false,
            speech_repair: false,
            word_shortcuts: false,
            correction_shortcut: false,
            asr_mode: "streaming".to_string(),
            long_dictation: false,
            pause_precompute: false,
            save_eval_cases: false,
            learn_skip_apps: String::new(),
            conservative_tail: false,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        Self::load_reporting(path).0
    }

    /// Load settings, and if the file exists but cannot be parsed, move it
    /// aside so a later save does not overwrite the original bytes.
    pub fn load_reporting(path: &Path) -> (Self, Option<String>) {
        match fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(settings) => (settings, None),
                Err(error) => {
                    let backup = backup_corrupt(path);
                    (
                        Self::default(),
                        Some(format!(
                            "设置文件无法解析（{error}），已改名为 {}",
                            backup.display()
                        )),
                    )
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => (Self::default(), None),
            Err(error) => (Self::default(), Some(format!("无法读取设置文件：{error}"))),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        crate::fsutil::write_atomic(path, text)
    }

    pub fn language_hint(&self) -> Option<String> {
        crate::chunker::normalize_language(&self.language)
    }

    pub fn gate_thresholds(&self) -> GateThresholds {
        thresholds(&self.strictness).unwrap_or(GateThresholds {
            threshold: 0.5,
            continue_threshold: 0.4,
        })
    }

    pub fn voiceprint(&self) -> Option<PathBuf> {
        let path = self.voiceprint_path.trim();
        if !self.use_voiceprint || path.is_empty() {
            return None;
        }
        Some(PathBuf::from(path))
    }

    /// True when the hold, snippet or correction key occupies F5–F7.
    pub fn word_shortcut_conflict(&self) -> bool {
        [&self.hold_key, &self.snippet_key, &self.correct_key]
            .into_iter()
            .any(|key| matches!(key.trim().to_ascii_uppercase().as_str(), "F5" | "F6" | "F7"))
    }

    pub fn learn_skipped(&self, app: &str) -> bool {
        let app = app.trim();
        if app.is_empty() {
            return false;
        }
        self.learn_skip_apps
            .split([',', '，', '、', ';', '；'])
            .map(|part| part.trim())
            .any(|part| !part.is_empty() && part.eq_ignore_ascii_case(app))
    }

    pub fn letter_word_list(&self) -> Vec<String> {
        self.letter_words
            .split([',', '，', '、', ';', '；'])
            .map(|part| part.trim())
            .filter(|part| part.chars().count() > 1)
            .map(|part| part.to_string())
            .collect()
    }

    pub fn hotword_score(&self) -> f32 {
        self.hotword_score.clamp(0.1, 5.0)
    }

    pub fn device_name(&self) -> Option<String> {
        let name = self.device.trim();
        if name.is_empty() {
            None
        } else {
            Some(name.to_string())
        }
    }

    pub fn models_path(&self, home: &Path) -> PathBuf {
        let value = self.models_dir.trim();
        if value.is_empty() {
            home.join("models")
        } else {
            PathBuf::from(value)
        }
    }

    pub fn clamp(&mut self) {
        // SenseVoice small int8 gains little beyond 4 threads; keep the
        // settings file, the UI slider and default_threads() consistent.
        self.threads = self.threads.clamp(1, 4);
        if !matches!(self.strictness.as_str(), "relaxed" | "standard" | "strict") {
            self.strictness = "standard".to_string();
        }
        if self.idle_unload_seconds > 0 {
            self.idle_unload_seconds = self.idle_unload_seconds.clamp(30, 3_600);
        }
        if !matches!(self.number_style.as_str(), "off" | "arabic" | "math") {
            self.number_style = "math".to_string();
        }
        if !matches!(self.join_letters.as_str(), "off" | "known" | "always") {
            self.join_letters = "known".to_string();
        }
        if self.toggle_silence_ms > 0 {
            self.toggle_silence_ms = self.toggle_silence_ms.clamp(800, 10_000);
        }
        self.hotword_score = self.hotword_score.clamp(0.1, 5.0);
        if self.preroll_ms > 0 {
            self.preroll_ms = self.preroll_ms.clamp(100, 1_000);
        }
        if self.short_hold_ms > 0 {
            self.short_hold_ms = self.short_hold_ms.clamp(400, 5_000);
        }
        if self.tail_grace_ms > 0 {
            self.tail_grace_ms = self.tail_grace_ms.clamp(200, 5_000);
        }
        self.recording_indicator_opacity = self.recording_indicator_opacity.clamp(0.30, 1.00);
        if !matches!(self.asr_mode.as_str(), "streaming" | "offline") {
            self.asr_mode = "streaming".to_string();
        }
    }

    pub fn streaming(&self) -> bool {
        self.asr_mode != "offline"
    }

    /// Long dictation uses the same press-to-start, press-to-stop rhythm.
    pub fn toggle_like(&self) -> bool {
        self.trigger_mode == "toggle" || self.long_dictation
    }

    pub fn recording_indicator_opacity(&self) -> f32 {
        self.recording_indicator_opacity.clamp(0.30, 1.00)
    }
}

pub fn settings_path(home: &Path) -> PathBuf {
    home.join("settings.json")
}

fn backup_corrupt(path: &Path) -> PathBuf {
    let mut backup = path.as_os_str().to_os_string();
    backup.push(".bad");
    let backup = PathBuf::from(backup);
    if backup.exists() {
        let _ = fs::remove_file(&backup);
    }
    let _ = fs::rename(path, &backup);
    backup
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let settings = Settings::default();
        assert_eq!(settings.language, "auto");
        assert!(settings.use_vad);
        assert!(settings.threads >= 1);
        assert!(settings.live_preview);
        assert_eq!(settings.idle_unload_seconds, 180);
        assert_eq!(settings.number_style, "math");
        assert_eq!(settings.join_letters, "known");
        assert_eq!(settings.toggle_silence_ms, 0);
        assert_eq!(settings.correct_key, "F9");
        assert!(settings.final_punctuation);
        assert!(settings.context_hotwords);
        assert!(!settings.join_spaced_uppercase);
        assert!((settings.hotword_score() - 1.5).abs() < 0.01);
        assert_eq!(settings.preroll_ms, 400);
        assert!(settings.letter_hotwords);
        assert!(settings.selection_clipboard);
        assert_eq!(settings.short_hold_ms, 1_500);
        assert_eq!(settings.tail_grace_ms, 800);
        assert!(settings.recording_indicator);
        assert!((settings.recording_indicator_opacity() - 0.70).abs() < 0.01);
        assert!(!settings.remove_fillers);
        assert!(!settings.speech_repair);
        assert!(!settings.word_shortcuts);
        assert!(!settings.correction_shortcut);
        assert!(!settings.word_shortcut_conflict());
        let mut conflict = Settings::default();
        conflict.hold_key = "F6".to_string();
        assert!(conflict.word_shortcut_conflict());
        assert_eq!(settings.asr_mode, "streaming");
        assert!(settings.streaming());
        assert!(!settings.long_dictation);
        assert!(!settings.pause_precompute);
        assert!(!settings.save_eval_cases);
        assert!(settings.learn_skip_apps.is_empty());
        assert!(!settings.conservative_tail);
        assert!(!settings.toggle_like());
    }

    #[test]
    fn unknown_fields_fall_back() {
        let settings = Settings::load(Path::new("does-not-exist.json"));
        assert_eq!(settings.strictness, "standard");
    }

    #[test]
    fn save_roundtrip_keeps_threads() {
        let dir = std::env::temp_dir().join(format!("local-voice-settings-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("settings.json");
        let mut settings = Settings::default();
        settings.threads = 3;
        settings.save(&path).expect("save");
        let loaded = Settings::load(&path);
        assert_eq!(loaded.threads, 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_settings_are_moved_aside() {
        let dir =
            std::env::temp_dir().join(format!("local-voice-settings-bad-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("settings.json");
        fs::write(&path, "{not json").expect("write");
        let (settings, problem) = Settings::load_reporting(&path);
        assert_eq!(settings.language, "auto");
        assert!(problem.is_some());
        assert!(!path.exists());
        assert!(dir.join("settings.json.bad").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
