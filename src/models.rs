use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    AsrModel,
    AsrTokens,
    Vad,
    Speaker,
    StreamEncoder,
    StreamDecoder,
    StreamJoiner,
    StreamTokens,
    StreamBpe,
}

impl Role {
    pub fn label(&self) -> &'static str {
        match self {
            Role::AsrModel => "asr",
            Role::AsrTokens => "tokens",
            Role::Vad => "vad",
            Role::Speaker => "speaker",
            Role::StreamEncoder => "stream-enc",
            Role::StreamDecoder => "stream-dec",
            Role::StreamJoiner => "stream-join",
            Role::StreamTokens => "stream-tok",
            Role::StreamBpe => "stream-bpe",
        }
    }

    pub fn is_streaming(self) -> bool {
        matches!(
            self,
            Role::StreamEncoder
                | Role::StreamDecoder
                | Role::StreamJoiner
                | Role::StreamTokens
                | Role::StreamBpe
        )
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

pub const XASR_ARCHIVE_FILE: &str =
    "sherpa-onnx-x-asr-480ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05.tar.bz2";
pub const XASR_ARCHIVE_SHA256: &str =
    "fa5f63d618e5a01526e275a358bb7772e403f84808a4769fba52cffd8160bf74";
pub const XASR_ARCHIVE_BYTES: u64 = 133_895_136;
pub const XASR_DIR_NAME: &str =
    "sherpa-onnx-x-asr-480ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05";
/// Earlier streaming zipformer pull. Dictation now uses the X-ASR files.
const UNUSED_HF_REPOS: &[&str] =
    &["csukuangfj__sherpa-onnx-streaming-zipformer-bilingual-zh-en-2023-02-20"];

pub const ASSETS: [Asset; 9] = [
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
    Asset {
        role: Role::StreamEncoder,
        file: "x-asr-encoder.int8.onnx",
        sha256: "908596dcc137a73b95be908ca55e88caa1b3dbbe8027c171615f4b0609c5eb1e",
        bytes: 155_278_641,
        ext: "onnx",
        subdir: "asr",
        hf_repo: None,
        hf_file: None,
    },
    Asset {
        role: Role::StreamDecoder,
        file: "x-asr-decoder.onnx",
        sha256: "a1cbc9eac2d5e3fb6617a218c67ad6daaa7f4e0fd225f08b2c22ab0413c8c257",
        bytes: 11_309_084,
        ext: "onnx",
        subdir: "asr",
        hf_repo: None,
        hf_file: None,
    },
    Asset {
        role: Role::StreamJoiner,
        file: "x-asr-joiner.int8.onnx",
        sha256: "aedb7fa697b2ab43f20499826fff7c997eea7d67db77be97769aeeeb726e63b3",
        bytes: 2_581_422,
        ext: "onnx",
        subdir: "asr",
        hf_repo: None,
        hf_file: None,
    },
    Asset {
        role: Role::StreamTokens,
        file: "x-asr-tokens.txt",
        sha256: "b818a60878b9aae978cbb8ad594acbd403d76d1af2e31ef4197c84e2dbdba27c",
        bytes: 58_806,
        ext: "txt",
        subdir: "asr",
        hf_repo: None,
        hf_file: None,
    },
    Asset {
        role: Role::StreamBpe,
        file: "x-asr-bpe.model",
        sha256: "f87a38025a5fdd1e4e9591f6a44bb81295097ce0b80df6f4ab9f44e52c64ca5f",
        bytes: 119_265,
        ext: "model",
        subdir: "asr",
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

#[derive(Clone)]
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
        self.is_present(asset) && self.marker(asset).is_file()
    }

    /// File is on disk with the expected size, even if it has not been hashed yet.
    pub fn is_present(&self, asset: &Asset) -> bool {
        fs::metadata(self.path(asset))
            .map(|meta| meta.len() == asset.bytes)
            .unwrap_or(false)
    }

    pub fn needs_verify(&self) -> bool {
        ASSETS
            .iter()
            .any(|asset| self.is_present(asset) && !self.marker(asset).is_file())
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
        if self.is_present(asset) {
            bail!(
                "model {} is present but not verified; run `local-voice models verify`",
                asset.file
            );
        }
        bail!(
            "model {} is missing; run `local-voice models download` or `local-voice models import <dir>`",
            asset.file
        )
    }

    pub fn all_present(&self) -> bool {
        ASSETS.iter().all(|asset| self.is_installed(asset))
    }

    /// Models required for live dictation. The speaker model is only needed
    /// when the voiceprint gate is on; enrollment still asks for it separately.
    pub fn ready_for_dictation(&self, need_speaker: bool, streaming: bool) -> bool {
        let asr_ready = if streaming {
            self.ready_for_streaming()
        } else {
            self.is_installed(asset(Role::AsrModel)) && self.is_installed(asset(Role::AsrTokens))
        };
        asr_ready
            && self.is_installed(asset(Role::Vad))
            && (!need_speaker || self.is_installed(asset(Role::Speaker)))
    }

    /// X-ASR encoder, decoder, joiner, and tokens used by streaming dictation.
    pub fn ready_for_streaming(&self) -> bool {
        [
            Role::StreamEncoder,
            Role::StreamDecoder,
            Role::StreamJoiner,
            Role::StreamTokens,
        ]
        .into_iter()
        .all(|role| self.is_installed(asset(role)))
    }

    /// Hotwords need the SentencePiece model that ships with X-ASR.
    pub fn ready_for_hotwords(&self) -> bool {
        self.ready_for_streaming() && self.is_installed(asset(Role::StreamBpe))
    }

    pub fn bpe_vocab_path(&self) -> PathBuf {
        self.models_dir().join("asr").join("x-asr-bpe.vocab")
    }

    pub fn missing_for_dictation(&self, need_speaker: bool, streaming: bool) -> usize {
        self.required_roles(need_speaker, streaming)
            .into_iter()
            .filter(|role| !self.is_installed(asset(*role)))
            .count()
    }

    fn required_roles(&self, need_speaker: bool, streaming: bool) -> Vec<Role> {
        let mut roles = if streaming {
            vec![
                Role::StreamEncoder,
                Role::StreamDecoder,
                Role::StreamJoiner,
                Role::StreamTokens,
                Role::Vad,
            ]
        } else {
            vec![Role::AsrModel, Role::AsrTokens, Role::Vad]
        };
        if need_speaker {
            roles.push(Role::Speaker);
        }
        roles
    }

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

    fn ensure_streaming_models<F>(&self, progress: &mut F) -> Result<Vec<String>>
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

        let cache = self.models_dir().join("x-asr");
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

    /// Drop install leftovers after the hashed files are in place: the X-ASR
    /// archive, its extracted copy, and unused HuggingFace pulls from earlier
    /// streaming models. Live models stay in `asr/`.
    pub fn prune_install_cache(&self) {
        self.prune_streaming_cache();
        self.prune_unused_hf_cache();
    }

    /// Drop the download archive and extracted copy after the hashed files
    /// are installed. The live models stay in `asr/`.
    pub fn prune_streaming_cache(&self) {
        if !self.ready_for_streaming() {
            return;
        }
        let cache = self.models_dir().join("x-asr");
        let archive = cache.join(XASR_ARCHIVE_FILE);
        let extracted = cache.join(XASR_DIR_NAME);
        let _ = fs::remove_file(&archive);
        let _ = fs::remove_file(cache.join(format!("{XASR_ARCHIVE_FILE}.part")));
        if extracted.is_dir() {
            let _ = fs::remove_dir_all(&extracted);
        }
    }

    fn prune_unused_hf_cache(&self) {
        let hf = self.models_dir().join("hf");
        for repo in UNUSED_HF_REPOS {
            let dir = hf.join(repo);
            if dir.is_dir() {
                let _ = fs::remove_dir_all(&dir);
            }
        }
        if hf.is_dir()
            && fs::read_dir(&hf)
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(false)
        {
            let _ = fs::remove_dir(&hf);
        }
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
                remove_download_part(&part);
                bail!("checksum mismatch: expected {expected}, got {digest}");
            }
        }

        fs::rename(&part, &target)
            .with_context(|| format!("cannot move {} into place", target.display()))?;
        remove_hasher_sidecar(&part);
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
            if ok {
                if !self.marker(asset).is_file() {
                    fs::write(self.marker(asset), b"ok")?;
                }
            } else if self.marker(asset).is_file() {
                let _ = fs::remove_file(self.marker(asset));
            }
            results.push((asset.file.to_string(), ok));
        }
        Ok(results)
    }

    /// Files that must pass before live dictation. The speaker model is only
    /// required when the voiceprint gate is on.
    fn adopt_if_valid(&self, asset: &Asset) -> Result<bool> {
        if self.is_installed(asset) {
            return Ok(true);
        }
        if !self.is_present(asset) {
            return Ok(false);
        }
        if sha256_file(&self.path(asset))? == asset.sha256 {
            fs::write(self.marker(asset), b"ok")?;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn required_for_dictation(
        need_speaker: bool,
        streaming: bool,
    ) -> impl Iterator<Item = &'static Asset> {
        ASSETS.iter().filter(move |asset| {
            let asr = if streaming {
                matches!(
                    asset.role,
                    Role::StreamEncoder
                        | Role::StreamDecoder
                        | Role::StreamJoiner
                        | Role::StreamTokens
                )
            } else {
                matches!(asset.role, Role::AsrModel | Role::AsrTokens)
            };
            asr || asset.role == Role::Vad || (need_speaker && asset.role == Role::Speaker)
        })
    }
}

pub fn local_name(asset: &Asset) -> String {
    format!("{}-{}", &asset.sha256[..16], asset.file)
}

fn xasr_archive_urls() -> Vec<String> {
    vec![
        crate::hf::resolve_url("lujihong/sherpa-onnx-asr", XASR_ARCHIVE_FILE),
        crate::hf::resolve_url("onemira/zipformer-zh-en-480ms-onnx", XASR_ARCHIVE_FILE),
        format!(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/{XASR_ARCHIVE_FILE}"
        ),
    ]
}

fn extract_tar_bz2(archive: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    let status = std::process::Command::new("tar")
        .arg("-xjf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .status()
        .context("cannot run tar to extract the X-ASR archive")?;
    if !status.success() {
        bail!("tar failed to extract {}", archive.display());
    }
    Ok(())
}

fn same_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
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
    thread_local! {
        static BUFFER: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    BUFFER.with(|slot| {
        let mut buffer = slot.borrow_mut();
        if buffer.len() != 1 << 20 {
            buffer.resize(1 << 20, 0);
        }
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        Ok(hex::encode(hasher.finalize()))
    })
}

/// Incremental SHA-256 that can be checkpointed next to a `.part` file, so a
/// resumed download does not re-read hundreds of megabytes just to rebuild
/// the hasher.
#[derive(Clone)]
struct Sha256State {
    state: [u32; 8],
    block: [u8; 64],
    filled: usize,
    bytes: u64,
}

const SHA256_INIT: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];
const HASHER_MAGIC: &[u8; 8] = b"LVSHA256";
const HASHER_VERSION: u32 = 1;
const HASHER_RECORD_LEN: usize = 8 + 4 + 8 + 32 + 1 + 64;

impl Sha256State {
    fn new() -> Self {
        Self {
            state: SHA256_INIT,
            block: [0; 64],
            filled: 0,
            bytes: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.bytes += data.len() as u64;
        if self.filled > 0 {
            let take = (64 - self.filled).min(data.len());
            self.block[self.filled..self.filled + take].copy_from_slice(&data[..take]);
            self.filled += take;
            data = &data[take..];
            if self.filled == 64 {
                compress_sha256_block(&mut self.state, &self.block);
                self.filled = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            compress_sha256_block(&mut self.state, &block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.filled = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.bytes.wrapping_mul(8);
        self.block[self.filled] = 0x80;
        self.filled += 1;
        if self.filled > 56 {
            self.block[self.filled..].fill(0);
            compress_sha256_block(&mut self.state, &self.block);
            self.block = [0; 64];
            self.filled = 0;
        }
        self.block[self.filled..56].fill(0);
        self.block[56..].copy_from_slice(&bit_len.to_be_bytes());
        compress_sha256_block(&mut self.state, &self.block);

        let mut out = [0u8; 32];
        for (index, word) in self.state.iter().enumerate() {
            out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn sidecar(part: &Path) -> PathBuf {
        let mut name = part.as_os_str().to_os_string();
        name.push(".sha");
        PathBuf::from(name)
    }

    fn save(&self, path: &Path) -> Result<()> {
        let mut record = [0u8; HASHER_RECORD_LEN];
        record[..8].copy_from_slice(HASHER_MAGIC);
        record[8..12].copy_from_slice(&HASHER_VERSION.to_le_bytes());
        record[12..20].copy_from_slice(&self.bytes.to_le_bytes());
        for (index, word) in self.state.iter().enumerate() {
            let start = 20 + index * 4;
            record[start..start + 4].copy_from_slice(&word.to_le_bytes());
        }
        record[52] = self.filled as u8;
        record[53..].copy_from_slice(&self.block);
        let tmp = {
            let mut name = path.as_os_str().to_os_string();
            name.push(".tmp");
            PathBuf::from(name)
        };
        fs::write(&tmp, record).with_context(|| format!("cannot write {}", tmp.display()))?;
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path)
            .with_context(|| format!("cannot move {} into place", tmp.display()))?;
        Ok(())
    }

    fn load(path: &Path, expected_bytes: u64) -> Option<Self> {
        let record = fs::read(path).ok()?;
        if record.len() != HASHER_RECORD_LEN || &record[..8] != HASHER_MAGIC {
            return None;
        }
        let version = u32::from_le_bytes(record[8..12].try_into().ok()?);
        let bytes = u64::from_le_bytes(record[12..20].try_into().ok()?);
        if version != HASHER_VERSION || bytes != expected_bytes {
            return None;
        }
        let mut state = [0u32; 8];
        for (index, word) in state.iter_mut().enumerate() {
            let start = 20 + index * 4;
            *word = u32::from_le_bytes(record[start..start + 4].try_into().ok()?);
        }
        let filled = record[52] as usize;
        if filled >= 64 || (bytes as usize % 64) != filled {
            return None;
        }
        let mut block = [0u8; 64];
        block.copy_from_slice(&record[53..]);
        Some(Self {
            state,
            block,
            filled,
            bytes,
        })
    }
}

fn compress_sha256_block(state: &mut [u32; 8], block: &[u8; 64]) {
    use sha2::digest::generic_array::GenericArray;
    let packed = GenericArray::clone_from_slice(block);
    sha2::compress256(state, std::slice::from_ref(&packed));
}

fn remove_hasher_sidecar(part: &Path) {
    let sidecar = Sha256State::sidecar(part);
    let _ = fs::remove_file(&sidecar);
    let mut tmp = sidecar.as_os_str().to_os_string();
    tmp.push(".tmp");
    let _ = fs::remove_file(PathBuf::from(tmp));
}

fn remove_download_part(part: &Path) {
    let _ = fs::remove_file(part);
    remove_hasher_sidecar(part);
}

const DOWNLOAD_ATTEMPTS: u32 = 4;

fn retryable_status(code: u16) -> bool {
    crate::hf::retryable_status(code)
}

fn retryable_io(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::UnexpectedEof
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::TimedOut
            | ErrorKind::Interrupted
            | ErrorKind::WouldBlock
            | ErrorKind::BrokenPipe
            | ErrorKind::NotConnected
    )
}

fn is_retryable(error: &anyhow::Error) -> bool {
    for cause in error.chain() {
        if let Some(ureq_error) = cause.downcast_ref::<ureq::Error>() {
            return match ureq_error {
                ureq::Error::Status(code, _) => retryable_status(*code),
                ureq::Error::Transport(_) => true,
            };
        }
        if let Some(io_error) = cause.downcast_ref::<std::io::Error>() {
            return retryable_io(io_error.kind());
        }
    }
    false
}

fn retry_delay(attempt: u32, error: &anyhow::Error) -> Duration {
    let mut status = None;
    let mut retry_after = None;
    for cause in error.chain() {
        if let Some(ureq_error) = cause.downcast_ref::<ureq::Error>() {
            status = match ureq_error {
                ureq::Error::Status(code, _) => Some(*code),
                ureq::Error::Transport(_) => None,
            };
            retry_after = crate::hf::retry_after_seconds(ureq_error);
            break;
        }
    }
    crate::hf::retry_delay(attempt, status, retry_after)
}

fn fetch_to_file<F>(url: &str, target: &Path, expected: u64, mut progress: F) -> Result<String>
where
    F: FnMut(u64, u64),
{
    let mut last_error = None;
    for attempt in 1..=DOWNLOAD_ATTEMPTS {
        match fetch_once(url, target, expected, &mut progress) {
            Ok(digest) => return Ok(digest),
            Err(error) if attempt < DOWNLOAD_ATTEMPTS && is_retryable(&error) => {
                thread::sleep(retry_delay(attempt, &error));
                last_error = Some(error);
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("download failed: {url}")))
}

fn content_range_total(header: &str) -> Option<u64> {
    let total = header.rsplit('/').next()?.trim();
    if total.is_empty() || total == "*" {
        return None;
    }
    total.parse().ok().filter(|value| *value > 0)
}

fn header_u64(response: &ureq::Response, name: &str) -> Option<u64> {
    response
        .header(name)
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
}

fn response_total(
    response: &ureq::Response,
    existing: u64,
    resume: bool,
    expected: u64,
    linked: u64,
) -> u64 {
    if let Some(total) = response
        .header("content-range")
        .and_then(content_range_total)
    {
        return total;
    }
    if let Some(size) = header_u64(response, "x-linked-size") {
        return size;
    }
    if linked > 0 {
        return linked;
    }
    let body = header_u64(response, "content-length").unwrap_or(0);
    if resume && body > 0 {
        existing + body
    } else if body > 0 {
        body
    } else {
        expected
    }
}

fn resolve_redirect(base: &str, location: &str) -> Result<String> {
    let location = location.trim();
    if location.is_empty() {
        bail!("redirect from {base} is missing Location");
    }
    if location.starts_with("https://") || location.starts_with("http://") {
        return Ok(location.to_string());
    }
    let scheme_end = base
        .find("://")
        .with_context(|| format!("download URL is missing a scheme: {base}"))?;
    let rest = &base[scheme_end + 3..];
    let host_end = rest.find('/').unwrap_or(rest.len());
    let origin = &base[..scheme_end + 3 + host_end];
    if location.starts_with('/') {
        Ok(format!("{origin}{location}"))
    } else {
        let prefix = base
            .rsplit_once('/')
            .map(|(head, _)| head)
            .unwrap_or(origin);
        Ok(format!("{prefix}/{location}"))
    }
}

fn fetch_response(url: &str, range_from: u64) -> Result<(ureq::Response, u64)> {
    let agent = crate::hf::agent_no_redirect();
    let mut current = url.to_string();
    let mut linked = 0u64;
    for _ in 0..8 {
        let mut request = agent.get(&current).set("User-Agent", "local-voice");
        if range_from > 0 {
            request = request.set("Range", &format!("bytes={range_from}-"));
        }
        let response = match request.call() {
            Ok(response) => response,
            Err(ureq::Error::Status(code, response)) if (300..400).contains(&code) => response,
            Err(error) => return Err(error).with_context(|| format!("request failed: {current}")),
        };
        if let Some(size) = header_u64(&response, "x-linked-size") {
            linked = size;
        }
        let status = response.status();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = response
                .header("location")
                .with_context(|| format!("redirect from {current} is missing Location"))?;
            current = resolve_redirect(&current, location)?;
            continue;
        }
        if status == 416 {
            bail!(ureq::Error::Status(416, response));
        }
        if !(200..300).contains(&status) {
            bail!(ureq::Error::Status(status, response));
        }
        return Ok((response, linked));
    }
    bail!("too many redirects while downloading {url}")
}

fn fetch_once<F>(url: &str, target: &Path, expected: u64, progress: &mut F) -> Result<String>
where
    F: FnMut(u64, u64),
{
    let mut existing = fs::metadata(target).map(|meta| meta.len()).unwrap_or(0);
    if expected > 0 && existing > expected {
        remove_download_part(target);
        existing = 0;
    }

    let (response, linked) = match fetch_response(url, existing) {
        Ok(pair) => pair,
        Err(error)
            if existing > 0
                && error.chain().any(|cause| {
                    matches!(
                        cause.downcast_ref::<ureq::Error>(),
                        Some(ureq::Error::Status(416, _))
                    )
                }) =>
        {
            remove_download_part(target);
            return fetch_once(url, target, expected, progress);
        }
        Err(error) => return Err(error),
    };

    let resume = existing > 0 && response.status() == 206;
    if existing > 0 && !resume {
        existing = 0;
    }

    let total = response_total(&response, existing, resume, expected, linked);
    let sidecar = Sha256State::sidecar(target);

    let mut hasher = Sha256State::new();
    let mut done = 0u64;
    let mut buffer = vec![0u8; 1 << 20];
    let mut last_report = 0u64;
    if resume {
        if let Some(saved) = Sha256State::load(&sidecar, existing) {
            hasher = saved;
            done = existing;
        } else {
            let mut prior = fs::File::open(target)
                .with_context(|| format!("cannot reopen {}", target.display()))?;
            loop {
                let read = prior.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
                done += read as u64;
                if done - last_report >= 1 << 20 {
                    progress(done, total);
                    last_report = done;
                }
            }
            let _ = hasher.save(&sidecar);
        }
    } else {
        remove_hasher_sidecar(target);
    }

    let file = if resume {
        OpenOptions::new()
            .append(true)
            .open(target)
            .with_context(|| format!("cannot append {}", target.display()))?
    } else {
        fs::File::create(target).with_context(|| format!("cannot create {}", target.display()))?
    };
    let mut writer = BufWriter::new(file);
    let mut reader = response.into_reader();

    if done > 0 {
        progress(done, total);
        last_report = done;
    }

    loop {
        let read = match reader.read(&mut buffer) {
            Ok(read) => read,
            Err(error) => {
                let _ = writer.flush();
                let _ = hasher.save(&sidecar);
                return Err(error).with_context(|| format!("cannot read {url}"));
            }
        };
        if read == 0 {
            break;
        }
        if let Err(error) = writer.write_all(&buffer[..read]) {
            let _ = writer.flush();
            let _ = hasher.save(&sidecar);
            return Err(error).with_context(|| format!("cannot write {}", target.display()));
        }
        hasher.update(&buffer[..read]);
        done += read as u64;
        if done - last_report >= 1 << 20 {
            let _ = writer.flush();
            let _ = hasher.save(&sidecar);
            progress(done, total);
            last_report = done;
        }
    }

    writer.flush()?;
    progress(done, if total > 0 { total } else { done });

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
        assert_eq!(ASSETS.len(), 9);
        assert_eq!(asset(Role::AsrModel).bytes, 239_233_841);
        assert_eq!(asset(Role::StreamEncoder).bytes, 155_278_641);
        assert_eq!(asset(Role::StreamBpe).bytes, 119_265);
        assert!(Role::StreamEncoder.is_streaming());
        assert!(Role::StreamBpe.is_streaming());
        assert!(!Role::AsrModel.is_streaming());
    }

    #[test]
    fn retries_transient_http_failures() {
        assert!(retryable_status(503));
        assert!(retryable_status(504));
        assert!(retryable_status(429));
        assert!(!retryable_status(404));
        assert!(!retryable_status(403));
        assert!(retryable_io(ErrorKind::UnexpectedEof));
        assert!(retryable_io(ErrorKind::ConnectionReset));
        assert!(!retryable_io(ErrorKind::PermissionDenied));
        assert_eq!(content_range_total("bytes 8192-54999/55000"), Some(55000));
        assert_eq!(content_range_total("bytes 8192-54999/*"), None);
        assert_eq!(
            resolve_redirect(
                "https://hf-mirror.com/owner/repo/resolve/main/tokens.txt",
                "/api/resolve-cache/models/owner/repo/tokens.txt"
            )
            .unwrap(),
            "https://hf-mirror.com/api/resolve-cache/models/owner/repo/tokens.txt"
        );
    }

    #[test]
    fn same_file_detects_identical_paths() {
        let dir =
            std::env::temp_dir().join(format!("local-voice-same-file-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("model.bin");
        fs::write(&path, b"abc").expect("write");
        assert!(same_file(&path, &path));
        let other = dir.join("other.bin");
        fs::write(&other, b"abc").expect("write");
        assert!(!same_file(&path, &other));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn present_files_without_markers_need_verify() {
        let dir =
            std::env::temp_dir().join(format!("local-voice-unverified-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = Store::new(&dir);
        let asset = asset(Role::Vad);
        let path = store.path(asset);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::File::create(&path).unwrap();
        file.set_len(asset.bytes).unwrap();
        assert!(store.is_present(asset));
        assert!(!store.is_installed(asset));
        assert!(store.needs_verify());
        let error = store.require(Role::Vad).unwrap_err().to_string();
        assert!(error.contains("not verified"), "{error}");
        fs::write(store.marker(asset), b"ok").unwrap();
        assert!(store.is_installed(asset));
        assert!(!store.needs_verify());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_install_cache_drops_unused_hf_zipformer() {
        let dir = std::env::temp_dir().join(format!(
            "local-voice-prune-hf-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let store = Store::new(&dir);
        let leftover = store
            .models_dir()
            .join("hf")
            .join(UNUSED_HF_REPOS[0]);
        fs::create_dir_all(&leftover).unwrap();
        fs::write(leftover.join("encoder-epoch-99-avg-1.int8.onnx"), b"old").unwrap();
        let keep = store.models_dir().join("hf").join("someone__custom-model");
        fs::create_dir_all(&keep).unwrap();
        fs::write(keep.join("model.onnx"), b"keep").unwrap();
        store.prune_install_cache();
        assert!(!leftover.exists());
        assert!(keep.join("model.onnx").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dictation_does_not_require_speaker_when_gate_is_off() {
        let dir = std::env::temp_dir().join(format!("local-voice-ready-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::new(&dir);
        assert!(!store.ready_for_dictation(false, false));
        assert!(!store.ready_for_dictation(false, true));
        assert_eq!(store.missing_for_dictation(false, false), 3);
        assert_eq!(store.missing_for_dictation(true, false), 4);
        assert_eq!(store.missing_for_dictation(false, true), 5);
        assert_eq!(Store::required_for_dictation(false, false).count(), 3);
        assert_eq!(Store::required_for_dictation(true, false).count(), 4);
        assert_eq!(Store::required_for_dictation(false, true).count(), 5);
    }

    #[test]
    fn checkpointed_hasher_matches_sha2() {
        let payload: Vec<u8> = (0..200_000).map(|index| (index % 251) as u8).collect();
        for len in [0usize, 1, 55, 56, 63, 64, 65, 1_000, payload.len()] {
            let mut hasher = Sha256State::new();
            hasher.update(&payload[..len]);
            assert_eq!(
                hex::encode(hasher.finalize()),
                hex::encode(Sha256::digest(&payload[..len])),
                "length {len}"
            );
        }

        let split = 80_000;
        let mut hasher = Sha256State::new();
        hasher.update(&payload[..split]);
        let dir = std::env::temp_dir().join(format!("local-voice-hasher-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let sidecar = dir.join("model.part.sha");
        hasher.save(&sidecar).unwrap();
        let mut restored = Sha256State::load(&sidecar, split as u64).expect("checkpoint");
        restored.update(&payload[split..]);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            hex::encode(restored.finalize()),
            hex::encode(Sha256::digest(&payload))
        );
        assert!(Sha256State::load(&sidecar, split as u64).is_none());
    }
}
