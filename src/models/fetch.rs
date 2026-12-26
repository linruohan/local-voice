use std::fs;

use anyhow::{bail, Context, Result};

use super::download::{fetch_to_file, remove_download_part, remove_hasher_sidecar};
use super::{catalog_model, entry_assets, AsrModel, Role, Store, ASSETS};

impl Store {
    pub fn download<F>(&self, base_url: &str, mut progress: F) -> Result<Vec<String>>
    where
        F: FnMut(&str, u64, u64),
    {
        let base = base_url.trim_end_matches('/');
        if base.is_empty() {
            bail!("no download base URL; pass --base-url or set LOCAL_VOICE_CDN");
        }

        let mut downloaded = Vec::new();

        for asset in ASSETS.iter() {
            if asset.role.is_streaming() {
                continue;
            }
            if self.adopt_if_valid(asset)? {
                continue;
            }

            let url = format!("{}/voice-models/{}.{}", base, asset.sha256, asset.ext);
            let target = self.path(asset);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }

            let part = target.with_extension(format!("{}.part", asset.ext));
            let digest = fetch_to_file(&url, &part, asset.bytes, |done, total| {
                progress(asset.file, done, total)
            })?;

            if digest != asset.sha256 {
                remove_download_part(&part);
                bail!(
                    "checksum mismatch for {}: expected {}, got {}",
                    asset.file,
                    asset.sha256,
                    digest
                );
            }

            fs::rename(&part, &target)
                .with_context(|| format!("cannot move {} into place", target.display()))?;
            remove_hasher_sidecar(&part);
            fs::write(self.marker(asset), b"ok")?;
            downloaded.push(asset.file.to_string());
        }

        downloaded.extend(self.ensure_streaming_models(&mut progress)?);
        Ok(downloaded)
    }

    pub fn download_hf<F>(&self, mut progress: F) -> Result<Vec<String>>
    where
        F: FnMut(&str, u64, u64),
    {
        let mut downloaded = Vec::new();
        let mut missing = Vec::new();

        for asset in ASSETS.iter() {
            if asset.role.is_streaming() || asset.role.is_qwen3() {
                continue;
            }
            if self.adopt_if_valid(asset)? {
                continue;
            }
            let (Some(repo), Some(file)) = (asset.hf_repo, asset.hf_file) else {
                missing.push(asset.file);
                continue;
            };

            let urls = crate::hf::resolve_urls(repo, file);
            let target = self.path(asset);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }

            let part = target.with_extension(format!("{}.part", asset.ext));
            let digest = fetch_mirrors(&urls, &part, asset.bytes, &mut |done, total| {
                progress(asset.file, done, total)
            })
            .with_context(|| format!("cannot download {repo}/{file}"))?;

            if digest != asset.sha256 {
                remove_download_part(&part);
                bail!(
                    "checksum mismatch for {} from HuggingFace: expected {}, got {}",
                    asset.file,
                    asset.sha256,
                    digest
                );
            }

            fs::rename(&part, &target)
                .with_context(|| format!("cannot move {} into place", target.display()))?;
            remove_hasher_sidecar(&part);
            fs::write(self.marker(asset), b"ok")?;
            downloaded.push(asset.file.to_string());
        }

        if !missing.is_empty() {
            eprintln!(
                "note: {} has no HuggingFace mirror and was skipped; use `models import <dir>` or `models pull`",
                missing.join(", ")
            );
        }

        downloaded.extend(self.ensure_streaming_models(&mut progress)?);
        Ok(downloaded)
    }
}

fn fetch_mirrors<F>(
    urls: &[String],
    part: &std::path::Path,
    expected: u64,
    progress: &mut F,
) -> Result<String>
where
    F: FnMut(u64, u64),
{
    let mut last_error = None;
    for url in urls {
        match fetch_to_file(url, part, expected, &mut *progress) {
            Ok(digest) => return Ok(digest),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("no download mirror configured")))
}

impl Store {
    /// Download one catalogue entry (as shown in the UI), trying the primary
    /// Hub and the mirror in turn. Only that entry's files and what it needs
    /// (VAD for an ASR model) are fetched.
    pub fn download_model<F>(&self, id: &str, mut progress: F) -> Result<Vec<String>>
    where
        F: FnMut(&str, u64, u64),
    {
        let entry =
            catalog_model(id).ok_or_else(|| anyhow::anyhow!("unknown model entry: {id}"))?;
        if !entry.download {
            bail!(
                "{} has no public download mirror; import it from a folder",
                entry.label
            );
        }
        if id == "x-asr" {
            let downloaded = self.ensure_streaming_models(&mut progress)?;
            let _ = self.ensure_bpe_vocab();
            return Ok(downloaded);
        }
        let mut downloaded = Vec::new();
        for asset in entry_assets(entry) {
            if self.adopt_if_valid(asset)? {
                continue;
            }
            let (Some(repo), Some(file)) = (asset.hf_repo, asset.hf_file) else {
                bail!(
                    "{} has no HuggingFace mirror; use `models import`",
                    asset.file
                );
            };
            let urls = crate::hf::resolve_urls(repo, file);
            let target = self.path(asset);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let part = target.with_extension(format!("{}.part", asset.ext));
            let digest = fetch_mirrors(&urls, &part, asset.bytes, &mut |done, total| {
                progress(asset.file, done, total)
            })?;
            if digest != asset.sha256 {
                remove_download_part(&part);
                bail!(
                    "checksum mismatch for {}: expected {}, got {}",
                    asset.file,
                    asset.sha256,
                    digest
                );
            }
            fs::rename(&part, &target)
                .with_context(|| format!("cannot move {} into place", target.display()))?;
            remove_hasher_sidecar(&part);
            fs::write(self.marker(asset), b"ok")?;
            downloaded.push(asset.file.to_string());
        }
        if entry.id == AsrModel::Qwen3.id() {
            let _ = self.ensure_qwen3_layout()?;
        }
        if entry.roles.contains(&Role::StreamBpe) || entry.id == "x-asr" {
            let _ = self.ensure_bpe_vocab();
        }
        Ok(downloaded)
    }
}
