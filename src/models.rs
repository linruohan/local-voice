use std::fs;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    AsrModel,
    AsrTokens,
    Vad,
    Speaker,
}

impl Role {
    pub fn label(&self) -> &'static str {
        match self {
            Role::AsrModel => "asr",
            Role::AsrTokens => "tokens",
            Role::Vad => "vad",
            Role::Speaker => "speaker",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Asset {
    pub role: Role,
    pub file: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
    pub ext: &'static str,
    pub subdir: &'static str,
    pub hf_repo: Option<&'static str>,
    pub hf_file: Option<&'static str>,
}

pub const ASSETS: [Asset; 4] = [
    Asset {
        role: Role::AsrModel,
        file: "sensevoice-small-int8.onnx",
        sha256: "c71f0ce00bec95b07744e116345e33d8cbbe08cef896382cf907bf4b51a2cd51",
        bytes: 239_233_841,
        ext: "onnx",
        subdir: "asr",
        hf_repo: Some("csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17"),
        hf_file: Some("model.int8.onnx"),
    },
    Asset {
        role: Role::AsrTokens,
        file: "sensevoice-small-tokens.txt",
        sha256: "f449eb28dc567533d7fa59be34e2abca8784f771850c78a47fb731a31429a1dc",
        bytes: 315_894,
        ext: "txt",
        subdir: "asr",
        hf_repo: Some("csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17"),
        hf_file: Some("tokens.txt"),
    },
    Asset {
        role: Role::Vad,
        file: "silero_vad.onnx",
        sha256: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
        bytes: 643_854,
        ext: "onnx",
        subdir: "",
        hf_repo: Some("R4kSo1997/sherpa-onnx-silero-vad-v5"),
        hf_file: Some("silero_vad.onnx"),
    },
    Asset {
        role: Role::Speaker,
        file: "3dspeaker_campplus_zh_en_16k_advanced.onnx",
        sha256: "aa3cfc16963a10586a9393f5035d6d6b57e98d358b347f80c2a30bf4f00ceba2",
        bytes: 28_281_164,
        ext: "onnx",
        subdir: "",
        hf_repo: None,
        hf_file: None,
    },
];

fn migrate_legacy_home(home: &std::path::Path) {
    if home.exists() {
        return;
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let legacy = PathBuf::from(local).join("local-voice");
    if !legacy.is_dir() || legacy == home {
        return;
    }
    if fs::rename(&legacy, home).is_ok() {
        return;
    }
    let _ = copy_dir(&legacy, home);
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

pub fn asset(role: Role) -> &'static Asset {
    ASSETS
        .iter()
        .find(|asset| asset.role == role)
        .expect("asset table is complete")
}

pub struct Store {
    home: PathBuf,
    models: PathBuf,
}

impl Store {
    pub fn new(home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        let models = home.join("models");
        Self { home, models }
    }

    pub fn with_models_dir(home: impl Into<PathBuf>, models: impl Into<PathBuf>) -> Self {
        Self {
            home: home.into(),
            models: models.into(),
        }
    }

    pub fn resolve(explicit: Option<&Path>) -> Result<Self> {
        if let Some(path) = explicit {
            return Ok(Self::new(path));
        }
        if let Some(value) = std::env::var_os("LOCAL_VOICE_HOME") {
            if !value.is_empty() {
                return Ok(Self::new(PathBuf::from(value)));
            }
        }
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("XDG_DATA_HOME"))
            .or_else(|| std::env::var_os("HOME"))
            .context("cannot determine a data directory; pass --home")?;
        let home = PathBuf::from(base).join("local-voice");
        migrate_legacy_home(&home);
        Ok(Self::new(home))
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn models_dir(&self) -> &Path {
        &self.models
    }

    pub fn path(&self, asset: &Asset) -> PathBuf {
        let mut dir = self.models_dir().to_path_buf();
        if !asset.subdir.is_empty() {
            dir = dir.join(asset.subdir);
        }
        dir.join(local_name(asset))
    }

    fn marker(&self, asset: &Asset) -> PathBuf {
        let mut name = local_name(asset);
        name.push_str(".verified");
        self.path(asset).with_file_name(name)
    }

    pub fn is_installed(&self, asset: &Asset) -> bool {
        let path = self.path(asset);
        match fs::metadata(&path) {
            Ok(meta) => meta.len() == asset.bytes && self.marker(asset).is_file(),
            Err(_) => false,
        }
    }

    pub fn statuses(&self) -> Vec<(&'static Asset, bool)> {
        ASSETS
            .iter()
            .map(|asset| (asset, self.is_installed(asset)))
            .collect()
    }

    pub fn require(&self, role: Role) -> Result<PathBuf> {
        let asset = asset(role);
        if self.is_installed(asset) {
            return Ok(self.path(asset));
        }
        bail!(
            "model {} is missing; run `local-voice models download` or `local-voice models import <dir>`",
            asset.file
        )
    }

    pub fn all_present(&self) -> bool {
        ASSETS.iter().all(|asset| self.is_installed(asset))
    }

    pub fn import_dir(&self, source: &Path) -> Result<Vec<String>> {
        if !source.is_dir() {
            bail!("{} is not a directory", source.display());
        }

        let mut files = Vec::new();
        collect_files(source, &mut files)?;

        let mut imported = Vec::new();

        for asset in ASSETS.iter() {
            if self.is_installed(asset) {
                continue;
            }

            let mut found: Option<PathBuf> = None;
            for candidate in &files {
                let size = fs::metadata(candidate).map(|meta| meta.len()).unwrap_or(0);
                if size != asset.bytes {
                    continue;
                }
                if sha256_file(candidate)? == asset.sha256 {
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
            fs::copy(&path, &target).with_context(|| {
                format!("cannot copy {} to {}", path.display(), target.display())
            })?;
            fs::write(self.marker(asset), b"ok")?;
            imported.push(format!("{} <- {}", asset.file, path.display()));
        }

        Ok(imported)
    }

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
            if self.is_installed(asset) {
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
                let _ = fs::remove_file(&part);
                bail!(
                    "checksum mismatch for {}: expected {}, got {}",
                    asset.file,
                    asset.sha256,
                    digest
                );
            }

            fs::rename(&part, &target)
                .with_context(|| format!("cannot move {} into place", target.display()))?;
            fs::write(self.marker(asset), b"ok")?;
            downloaded.push(asset.file.to_string());
        }

        Ok(downloaded)
    }

    pub fn download_hf<F>(&self, mut progress: F) -> Result<Vec<String>>
    where
        F: FnMut(&str, u64, u64),
    {
        let mut downloaded = Vec::new();
        let mut missing = Vec::new();

        for asset in ASSETS.iter() {
            if self.is_installed(asset) {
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
                let _ = fs::remove_file(&part);
                bail!(
                    "checksum mismatch for {} from HuggingFace: expected {}, got {}",
                    asset.file,
                    asset.sha256,
                    digest
                );
            }

            fs::rename(&part, &target)
                .with_context(|| format!("cannot move {} into place", target.display()))?;
            fs::write(self.marker(asset), b"ok")?;
            downloaded.push(asset.file.to_string());
        }

        if downloaded.is_empty() && !missing.is_empty() {
            bail!(
                "no HuggingFace mirror for: {}; use `models import <dir>` or `models pull`",
                missing.join(", ")
            );
        }
        if !missing.is_empty() {
            eprintln!(
                "note: {} has no HuggingFace mirror and was skipped",
                missing.join(", ")
            );
        }

        Ok(downloaded)
    }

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
        let dir = self.models_dir().join("hf").join(repo.replace('/', "__"));
        fs::create_dir_all(&dir)?;
        let target = dir.join(name);
        let part = dir.join(format!("{name}.part"));

        let digest = fetch_to_file(&url, &part, 0, |done, total| progress(name, done, total))
            .with_context(|| format!("cannot download {url}"))?;

        if let Some(expected) = expected_sha {
            if !expected.eq_ignore_ascii_case(&digest) {
                let _ = fs::remove_file(&part);
                bail!("checksum mismatch: expected {expected}, got {digest}");
            }
        }

        fs::rename(&part, &target)
            .with_context(|| format!("cannot move {} into place", target.display()))?;
        Ok(target)
    }
    pub fn verify(&self) -> Result<Vec<(String, bool)>> {
        let mut results = Vec::new();
        for asset in ASSETS.iter() {
            let path = self.path(asset);
            let ok = if path.is_file() {
                let size = fs::metadata(&path)?.len();
                size == asset.bytes && sha256_file(&path)? == asset.sha256
            } else {
                false
            };
            if ok && !self.marker(asset).is_file() {
                fs::write(self.marker(asset), b"ok")?;
            }
            results.push((asset.file.to_string(), ok));
        }
        Ok(results)
    }
}

pub fn local_name(asset: &Asset) -> String {
    format!("{}-{}", &asset.sha256[..16], asset.file)
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file =
        fs::File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn fetch_to_file<F>(url: &str, target: &Path, expected: u64, mut progress: F) -> Result<String>
where
    F: FnMut(u64, u64),
{
    let response = crate::hf::agent()
        .get(url)
        .call()
        .with_context(|| format!("request failed: {url}"))?;

    let total = response
        .header("content-length")
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(expected);

    let mut reader = response.into_reader();
    let file =
        fs::File::create(target).with_context(|| format!("cannot create {}", target.display()))?;
    let mut writer = BufWriter::new(file);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut done = 0u64;
    let mut last_report = 0u64;

    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read])?;
        hasher.update(&buffer[..read]);
        done += read as u64;
        if done - last_report >= 1 << 20 {
            progress(done, total);
            last_report = done;
        }
    }

    writer.flush()?;
    progress(done, total);

    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_names_are_short_hashes() {
        let name = local_name(asset(Role::Vad));
        assert!(name.starts_with("9e2449e1087496d8-"));
        assert!(name.ends_with("silero_vad.onnx"));
    }

    #[test]
    fn asset_sizes_match_manifest() {
        assert_eq!(ASSETS.len(), 4);
        assert_eq!(asset(Role::AsrModel).bytes, 239_233_841);
    }
}
