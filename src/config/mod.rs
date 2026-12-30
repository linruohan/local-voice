use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Settings stay a flat JSON object so existing settings.json files keep loading.
/// Nested groups are flattened on disk; the UI binds each page to one group.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(flatten)]
    pub engine: EngineSettings,
    #[serde(flatten)]
    pub keys: KeySettings,
    #[serde(flatten)]
    pub polish: PolishSettings,
    #[serde(flatten)]
    pub typing: TypingSettings,
    #[serde(flatten)]
    pub learn: LearnSettings,
    #[serde(flatten)]
    pub models: ModelSettings,
}

pub use engine_key::EngineKey;
pub use groups::*;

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

mod access;
mod access_engine;
mod clamp;
mod engine_key;
mod groups;

#[cfg(test)]
mod tests;
