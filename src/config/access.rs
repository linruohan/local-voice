use std::path::{Path, PathBuf};

use crate::gate::{thresholds, GateThresholds};

use super::Settings;

impl Settings {
    pub fn language_hint(&self) -> Option<String> {
        crate::chunker::normalize_language(&self.engine.language)
    }

    pub fn gate_thresholds(&self) -> GateThresholds {
        thresholds(&self.engine.strictness).unwrap_or(GateThresholds {
            threshold: 0.5,
            continue_threshold: 0.4,
        })
    }

    pub fn voiceprint(&self) -> Option<PathBuf> {
        let path = self.engine.voiceprint_path.trim();
        if !self.engine.use_voiceprint || path.is_empty() {
            return None;
        }
        Some(PathBuf::from(path))
    }

    /// True when the hold, snippet or correction key occupies F5–F7.
    pub fn word_shortcut_conflict(&self) -> bool {
        [
            &self.keys.hold_key,
            &self.keys.snippet_key,
            &self.keys.correct_key,
        ]
        .into_iter()
        .any(|key| matches!(key.trim().to_ascii_uppercase().as_str(), "F5" | "F6" | "F7"))
    }

    pub fn learn_skipped(&self, app: &str) -> bool {
        let app = app.trim();
        if app.is_empty() {
            return false;
        }
        self.learn
            .learn_skip_apps
            .split([',', '，', '、', ';', '；'])
            .map(|part| part.trim())
            .any(|part| !part.is_empty() && part.eq_ignore_ascii_case(app))
    }

    pub fn letter_word_list(&self) -> Vec<String> {
        self.polish
            .letter_words
            .split([',', '，', '、', ';', '；'])
            .map(|part| part.trim())
            .filter(|part| part.chars().count() > 1)
            .map(|part| part.to_string())
            .collect()
    }

    pub fn hotword_score(&self) -> f32 {
        self.engine.hotword_score.clamp(0.1, 5.0)
    }

    pub fn device_name(&self) -> Option<String> {
        let name = self.engine.device.trim();
        if name.is_empty() {
            None
        } else {
            Some(name.to_string())
        }
    }

    pub fn models_path(&self, home: &Path) -> PathBuf {
        let value = self.models.models_dir.trim();
        if value.is_empty() {
            home.join("models")
        } else {
            PathBuf::from(value)
        }
    }
}
