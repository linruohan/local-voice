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
