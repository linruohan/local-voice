use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::Dictionary;

impl Dictionary {
    pub fn load(path: &Path) -> Self {
        Self::load_reporting(path).0
    }

    /// Load the dictionary, and if the file exists but cannot be parsed, move
    /// it aside so a later save does not overwrite the original terms.
    pub fn load_reporting(path: &Path) -> (Self, Option<String>) {
        match fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<Dictionary>(&text) {
                Ok(mut dictionary) => {
                    dictionary.normalize_variants();
                    dictionary.prune_stale_pending();
                    dictionary.demote_stale_auto_rules();
                    (dictionary, None)
                }
                Err(error) => {
                    let backup = backup_corrupt(path);
                    (
                        Self::default(),
                        Some(format!(
                            "词库文件无法解析（{error}），已改名为 {}",
                            backup.display()
                        )),
                    )
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (Self::default(), None),
            Err(error) => (Self::default(), Some(format!("无法读取词库文件：{error}"))),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let text = serde_json::to_string_pretty(self)?;
        crate::fsutil::write_atomic(path, text)
            .with_context(|| format!("cannot write {}", path.display()))?;
        Ok(())
    }

    pub fn path_in(home: &Path) -> PathBuf {
        home.join("dictionary.json")
    }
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
