use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use super::download::fetch_to_file;
use super::{local_name, Store, ASSETS};

const DEFAULT_ZIP_BASE: &str =
    "https://hk.gh-proxy.org/https://github.com/linruohan/local-voice/releases/download/v0.7.0";

const ZIP_MODELS: &[(&str, &str)] = &[
    ("sensevoice", "local-voice-models-sensevoice.zip"),
    ("qwen3-0.6b", "local-voice-models-qwen3-0.6b.zip"),
    ("x-asr", "local-voice-models-x-asr.zip"),
    ("silero-vad", "local-voice-models-silero-vad.zip"),
    ("vad", "local-voice-models-silero-vad.zip"),
    ("speaker", "local-voice-models-speaker.zip"),
];

impl Store {
    /// Extract a model zip and place every recognised model file into its
    /// canonical per-model directory, then run the normal checksum verify.
    pub fn install_zip(&self, zip: &Path) -> Result<Vec<(String, bool)>> {
        let file = File::open(zip).with_context(|| format!("cannot open {}", zip.display()))?;
        let mut archive = zip::ZipArchive::new(file)
            .with_context(|| format!("cannot read zip {}", zip.display()))?;

        let temp = self.models_dir().join("cache").join(format!(
            "zip-import-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(&temp)?;

        let result = (|| -> Result<Vec<(String, bool)>> {
            for index in 0..archive.len() {
                let mut entry = archive.by_index(index)?;
                let Some(relative) = entry.enclosed_name() else {
                    continue;
                };
                let dest = temp.join(relative);
                if entry.is_dir() {
                    fs::create_dir_all(&dest)?;
                    continue;
                }
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out = File::create(&dest)?;
                io::copy(&mut entry, &mut out)?;
            }

            let mut files = Vec::new();
            collect_extracted(&temp, &mut files)?;

            let mut touched = Vec::new();
            for asset in ASSETS.iter() {
                let hashed = local_name(asset);
                let candidate = files.iter().find(|path| {
                    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                        return false;
                    };
                    name == hashed || (asset.role.keeps_canonical_name() && name == asset.file)
                });
                let Some(source) = candidate else {
                    continue;
                };
                let target = self.path(asset);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let _ = fs::remove_file(self.marker(asset));
                if !same_path(source, &target) {
                    fs::copy(source, &target).with_context(|| {
                        format!(
                            "cannot install {} to {}",
                            source.display(),
                            target.display()
                        )
                    })?;
                }
                touched.push(asset.file.to_string());
            }
            if touched.is_empty() {
                bail!("no model files recognised in {}", zip.display());
            }

            let _ = self.ensure_bpe_vocab();
            let verified = self.verify()?;
            let results: Vec<(String, bool)> = verified
                .into_iter()
                .filter(|(file, _)| touched.contains(file))
                .collect();
            let failed: Vec<&str> = results
                .iter()
                .filter(|(_, ok)| !ok)
                .map(|(file, _)| file.as_str())
                .collect();
            if !failed.is_empty() {
                bail!("model zip files failed verification: {}", failed.join(", "));
            }
            Ok(results)
        })();

        let _ = fs::remove_dir_all(&temp);
        result
    }

    /// Download prebuilt model zip archives, extract them into the model
    /// directories and verify every installed file.
    pub fn download_zip<F>(
        &self,
        base_url: Option<&str>,
        model: Option<&str>,
        mut progress: F,
    ) -> Result<Vec<(String, bool)>>
    where
        F: FnMut(&str, u64, u64),
    {
        let base = base_url
            .map(str::to_string)
            .or_else(|| std::env::var("LOCAL_VOICE_ZIP_BASE").ok())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_ZIP_BASE.to_string());
        let base = base.trim_end_matches('/');

        let zips: Vec<&str> = match model {
            Some(key) => {
                let key = key.trim().to_ascii_lowercase();
                let found: Vec<&str> = ZIP_MODELS
                    .iter()
                    .filter(|(name, _)| *name == key)
                    .map(|(_, file)| *file)
                    .collect();
                if found.is_empty() {
                    bail!(
                        "unknown zip model `{key}`; available: sensevoice, qwen3-0.6b, x-asr, silero-vad, speaker"
                    );
                }
                found
            }
            None => {
                let mut all = Vec::new();
                for (_, file) in ZIP_MODELS {
                    if !all.contains(file) {
                        all.push(*file);
                    }
                }
                all
            }
        };

        let cache = self.models_dir().join("cache").join("zips");
        fs::create_dir_all(&cache)?;
        let mut results = Vec::new();
        for name in zips {
            let url = format!("{base}/{name}");
            let part = cache.join(format!("{name}.part"));
            let target = cache.join(name);
            fetch_to_file(&url, &part, 0, |done, total| progress(name, done, total))?;
            super::download::remove_hasher_sidecar(&part);
            if target.exists() {
                let _ = fs::remove_file(&target);
            }
            fs::rename(&part, &target)
                .with_context(|| format!("cannot move {} into place", target.display()))?;
            let installed = self.install_zip(&target)?;
            let _ = fs::remove_file(&target);
            results.extend(installed);
        }
        Ok(results)
    }
}

fn collect_extracted(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_extracted(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

fn same_path(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}
