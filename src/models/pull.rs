use std::fs;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};

use super::download::{fetch_to_file, remove_download_part, remove_hasher_sidecar};
use super::Store;

impl Store {
    pub fn pull<F>(
        &self,
        repo: &str,
        file: &str,
        expected_sha: Option<&str>,
        mut progress: F,
    ) -> Result<PathBuf>
    where
        F: FnMut(&str, u64, u64),
    {
        crate::hf::check_repo(repo)?;
        let url = crate::hf::resolve_url(repo, file);
        let name = file.rsplit('/').next().unwrap_or("model.bin");
        let dir = self
            .models_dir()
            .join("cache")
            .join("hf")
            .join(repo.replace('/', "__"));
        fs::create_dir_all(&dir)?;
        let target = dir.join(name);
        let part = dir.join(format!("{name}.part"));

        let digest = fetch_to_file(&url, &part, 0, |done, total| progress(name, done, total))
            .with_context(|| format!("cannot download {url}"))?;

        if let Some(expected) = expected_sha {
            if !expected.eq_ignore_ascii_case(&digest) {
                remove_download_part(&part);
                bail!("checksum mismatch: expected {expected}, got {digest}");
            }
        }

        fs::rename(&part, &target)
            .with_context(|| format!("cannot move {} into place", target.display()))?;
        remove_hasher_sidecar(&part);
        Ok(target)
    }
}
