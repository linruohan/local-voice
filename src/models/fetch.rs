use std::fs;

use anyhow::{bail, Context, Result};

use super::download::{fetch_to_file, remove_download_part, remove_hasher_sidecar};
use super::{Store, ASSETS};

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
            if asset.role.is_streaming() {
                continue;
            }
            if self.adopt_if_valid(asset)? {
                continue;
            }
            let (Some(repo), Some(file)) = (asset.hf_repo, asset.hf_file) else {
                missing.push(asset.file);
                continue;
            };

            let url = crate::hf::resolve_url(repo, file);
            let target = self.path(asset);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }

            let part = target.with_extension(format!("{}.part", asset.ext));
            let digest = fetch_to_file(&url, &part, asset.bytes, |done, total| {
                progress(asset.file, done, total)
            })
            .with_context(|| format!("cannot download {url}"))?;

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
