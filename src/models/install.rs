use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use super::{asset, collect_files, same_file, sha256_file, Role, Store, ASSETS};

impl Store {
    pub fn import_dir(&self, source: &Path) -> Result<Vec<String>> {
        if !source.is_dir() {
            bail!("{} is not a directory", source.display());
        }

        let mut files = Vec::new();
        collect_files(source, &mut files)?;

        let mut imported = Vec::new();
        let mut hashes: HashMap<PathBuf, String> = HashMap::new();

        for asset in ASSETS.iter() {
            if self.adopt_if_valid(asset)? {
                continue;
            }

            let mut found: Option<PathBuf> = None;
            for candidate in &files {
                let size = fs::metadata(candidate).map(|meta| meta.len()).unwrap_or(0);
                if size != asset.bytes {
                    continue;
                }
                let digest = if let Some(cached) = hashes.get(candidate) {
                    cached.clone()
                } else {
                    let digest = sha256_file(candidate)?;
                    hashes.insert(candidate.clone(), digest.clone());
                    digest
                };
                if digest == asset.sha256 {
                    found = Some(candidate.clone());
                    break;
                }
            }

            let Some(path) = found else {
                continue;
            };

            let target = self.path(asset);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            if !same_file(&path, &target) {
                fs::copy(&path, &target).with_context(|| {
                    format!("cannot copy {} to {}", path.display(), target.display())
                })?;
            }
            fs::write(self.marker(asset), b"ok")?;
            imported.push(format!("{} <- {}", asset.file, path.display()));
        }

        let _ = self.ensure_bpe_vocab();
        Ok(imported)
    }

    pub fn ensure_bpe_vocab(&self) -> Result<Option<PathBuf>> {
        if !self.is_installed(asset(Role::StreamBpe))
            && !self.adopt_if_valid(asset(Role::StreamBpe))?
        {
            return Ok(None);
        }
        let model = self.path(asset(Role::StreamBpe));
        let vocab = self.bpe_vocab_path();
        let stale = match (fs::metadata(&vocab), fs::metadata(&model)) {
            (Ok(vocab_meta), Ok(model_meta)) => vocab_meta
                .modified()
                .ok()
                .zip(model_meta.modified().ok())
                .map(|(vocab_time, model_time)| vocab_time < model_time)
                .unwrap_or(true),
            _ => true,
        };
        if stale {
            crate::bpe::write_vocab(&model, &vocab)?;
        }
        Ok(Some(vocab))
    }
}
