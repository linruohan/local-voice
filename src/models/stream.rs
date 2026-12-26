use std::fs;

use anyhow::{bail, Context, Result};

use super::download::{fetch_to_file, remove_download_part, remove_hasher_sidecar};
use super::{extract_tar_bz2, same_file, sha256_file, xasr_archive_urls, Role, Store, ASSETS};
use super::{XASR_ARCHIVE_BYTES, XASR_ARCHIVE_FILE, XASR_ARCHIVE_SHA256, XASR_DIR_NAME};

impl Store {
    pub(in crate::models) fn ensure_streaming_models<F>(
        &self,
        progress: &mut F,
    ) -> Result<Vec<String>>
    where
        F: FnMut(&str, u64, u64),
    {
        let mut pending = Vec::new();
        for asset in ASSETS.iter().filter(|asset| asset.role.is_streaming()) {
            if !self.adopt_if_valid(asset)? {
                pending.push(asset);
            }
        }
        if pending.is_empty() {
            let _ = self.ensure_bpe_vocab();
            self.prune_install_cache();
            return Ok(Vec::new());
        }

        let cache = self.models_dir().join("cache").join("x-asr");
        fs::create_dir_all(&cache)?;
        let archive = cache.join(XASR_ARCHIVE_FILE);
        if !(archive.is_file()
            && fs::metadata(&archive)?.len() == XASR_ARCHIVE_BYTES
            && sha256_file(&archive)? == XASR_ARCHIVE_SHA256)
        {
            let part = cache.join(format!("{XASR_ARCHIVE_FILE}.part"));
            let mut last_error = None;
            let mut digest = None;
            for url in xasr_archive_urls() {
                match fetch_to_file(&url, &part, XASR_ARCHIVE_BYTES, |done, total| {
                    progress(XASR_ARCHIVE_FILE, done, total)
                }) {
                    Ok(value) => {
                        digest = Some(value);
                        break;
                    }
                    Err(error) => last_error = Some(error),
                }
            }
            let digest = digest.ok_or_else(|| {
                last_error.unwrap_or_else(|| anyhow::anyhow!("cannot download X-ASR archive"))
            })?;
            if digest != XASR_ARCHIVE_SHA256 {
                remove_download_part(&part);
                bail!(
                    "checksum mismatch for X-ASR archive: expected {}, got {}",
                    XASR_ARCHIVE_SHA256,
                    digest
                );
            }
            fs::rename(&part, &archive)
                .with_context(|| format!("cannot move {} into place", archive.display()))?;
            remove_hasher_sidecar(&part);
        }

        let extracted = cache.join(XASR_DIR_NAME);
        if !extracted.join("encoder.int8.onnx").is_file() {
            extract_tar_bz2(&archive, &cache)?;
        }

        let mut downloaded = Vec::new();
        for asset in pending {
            let source_name = match asset.role {
                Role::StreamEncoder => "encoder.int8.onnx",
                Role::StreamDecoder => "decoder.onnx",
                Role::StreamJoiner => "joiner.int8.onnx",
                Role::StreamTokens => "tokens.txt",
                Role::StreamBpe => "bpe.model",
                _ => continue,
            };
            let source = extracted.join(source_name);
            if !source.is_file() {
                bail!("X-ASR archive is missing {source_name}");
            }
            let digest = sha256_file(&source)?;
            if digest != asset.sha256 {
                bail!(
                    "checksum mismatch for {}: expected {}, got {}",
                    asset.file,
                    asset.sha256,
                    digest
                );
            }
            let target = self.path(asset);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            if !same_file(&source, &target) {
                fs::copy(&source, &target).with_context(|| {
                    format!("cannot copy {} to {}", source.display(), target.display())
                })?;
            }
            fs::write(self.marker(asset), b"ok")?;
            downloaded.push(asset.file.to_string());
        }
        let _ = self.ensure_bpe_vocab();
        self.prune_install_cache();
        Ok(downloaded)
    }
}
