//! Removing the files of one catalogue model from the models directory.

use std::fs;

use anyhow::{bail, Result};

use super::download::remove_download_part;
use super::{catalog_model, Store};

impl Store {
    /// Delete one catalogue entry's files (and its `.verified` markers and
    /// `.part` leftovers). Shared files such as the VAD stay. Returns the
    /// display names of the files that were removed.
    pub fn remove_model(&self, id: &str) -> Result<Vec<String>> {
        let entry =
            catalog_model(id).ok_or_else(|| anyhow::anyhow!("unknown model entry: {id}"))?;
        let mut removed = Vec::new();
        for asset in entry.assets() {
            let path = self.path(asset);
            if path.is_file() {
                fs::remove_file(&path).map_err(|error| {
                    anyhow::anyhow!("cannot remove {}: {error}", path.display())
                })?;
                removed.push(asset.file.to_string());
            }
            let marker = self.marker(asset);
            let _ = fs::remove_file(&marker);
            let part = path.with_extension(format!("{}.part", asset.ext));
            if part.exists() {
                remove_download_part(&part);
            }
        }
        if id == "qwen3-0.6b" {
            let dir = self.qwen3_tokenizer_dir();
            if dir.exists() {
                fs::remove_dir_all(&dir)?;
            }
        }
        if id == "x-asr" {
            let cache = self.models_dir().join("cache").join("x-asr");
            if cache.exists() {
                fs::remove_dir_all(&cache)?;
            }
            let _ = fs::remove_file(self.bpe_vocab_path());
        }
        if removed.is_empty() && !entry.partial(self) {
            bail!("{} is not installed", entry.label);
        }
        Ok(removed)
    }
}
