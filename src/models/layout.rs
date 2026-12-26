//! One-time, idempotent migration from the old flat layout
//! (`models/asr/<hash>-file`, root `/`, `asr/qwen3/...`, `asr/qwen3-tokenizer/`)
//! to per-model folders (`sensevoice/`, `qwen3/`, `qwen3/tokenizer/`,
//! `x-asr/`, `vad/`, `speaker/`) with caches under `cache/`.

use std::fs;
use std::path::{Path, PathBuf};

use super::{local_name, Asset, Role, Store, ASSETS};

impl Store {
    pub(super) fn migrate_layout(&self) {
        let root = self.models_dir();
        if !root.is_dir() {
            return;
        }
        self.move_cache_dirs();

        for asset in &ASSETS {
            let Some((old_file, old_marker)) = self.old_paths(asset) else {
                continue;
            };
            let new_file = self.path(asset);
            let new_marker = self.marker(asset);
            move_file(&old_file, &new_file);
            if old_marker.is_file() && !new_marker.is_file() && new_file.is_file() {
                if let Some(parent) = new_marker.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::rename(&old_marker, &new_marker);
            }
        }

        // Old derived files.
        let old_vocab = root.join("asr").join("x-asr-bpe.vocab");
        let new_vocab = self.bpe_vocab_path();
        move_file(&old_vocab, &new_vocab);

        // The old qwen3-tokenizer folder was a duplicate of the tokenizer
        // assets; drop it once the canonical qwen3/tokenizer files exist.
        let old_tok = root.join("asr").join("qwen3-tokenizer");
        if old_tok.exists() && self.qwen3_tokenizer_dir().join("vocab.json").is_file() {
            let _ = fs::remove_dir_all(&old_tok);
        }

        for dir in [
            root.join("asr").join("qwen3"),
            root.join("asr"),
            root.join("hf"),
        ] {
            let _ = fs::remove_dir(&dir);
        }
    }

    /// The old cache folders lived at `models/x-asr` and `models/hf`.
    /// Move them under `models/cache/` before the new `x-asr/` model folder
    /// takes that name; an empty leftover folder is just removed.
    fn move_cache_dirs(&self) {
        let root = self.models_dir();
        let cache = root.join("cache");
        let old_cache = root.join("x-asr");
        let new_cache = cache.join("x-asr");
        let new_layout_present = ASSETS.iter().any(|asset| {
            asset.role.is_streaming() && root.join("x-asr").join(local_name(asset)).is_file()
        });
        if old_cache.is_dir() && !new_cache.exists() && !new_layout_present {
            let has_cache_data = fs::read_dir(&old_cache)
                .map(|entries| {
                    entries.flatten().any(|entry| {
                        let name = entry.file_name().to_string_lossy().to_string();
                        entry.path().is_dir()
                            || name.ends_with(".tar.bz2")
                            || name.ends_with(".part")
                    })
                })
                .unwrap_or(false);
            if has_cache_data {
                let _ = fs::create_dir_all(&cache);
                let _ = fs::rename(&old_cache, &new_cache);
            } else if fs::read_dir(&old_cache)
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(false)
            {
                let _ = fs::remove_dir(&old_cache);
            }
        }
        let old_hf = root.join("hf");
        let new_hf = cache.join("hf");
        if old_hf.is_dir() && !new_hf.exists() {
            let _ = fs::create_dir_all(&cache);
            let _ = fs::rename(&old_hf, &new_hf);
        }
    }

    fn old_paths(&self, asset: &Asset) -> Option<(PathBuf, PathBuf)> {
        let root = self.models_dir();
        let hashed = local_name(asset);
        match asset.role {
            Role::AsrModel | Role::AsrTokens => {
                let dir = root.join("asr");
                Some((dir.join(&hashed), dir.join(format!("{hashed}.verified"))))
            }
            Role::StreamEncoder
            | Role::StreamDecoder
            | Role::StreamJoiner
            | Role::StreamTokens
            | Role::StreamBpe => {
                let dir = root.join("asr");
                Some((dir.join(&hashed), dir.join(format!("{hashed}.verified"))))
            }
            Role::Vad | Role::Speaker => {
                Some((root.join(&hashed), root.join(format!("{hashed}.verified"))))
            }
            Role::Qwen3Conv | Role::Qwen3Encoder | Role::Qwen3Decoder => {
                let dir = root.join("asr").join("qwen3");
                Some((dir.join(&hashed), dir.join(format!("{hashed}.verified"))))
            }
            Role::Qwen3Vocab | Role::Qwen3Merges | Role::Qwen3TokenizerConfig => {
                // Prefer the hashed file in asr/qwen3, fall back to the old
                // derived copy in asr/qwen3-tokenizer.
                let old_hashed = root.join("asr").join("qwen3").join(&hashed);
                if old_hashed.is_file() {
                    let dir = root.join("asr").join("qwen3");
                    return Some((old_hashed, dir.join(format!("{hashed}.verified"))));
                }
                let old_copy = root.join("asr").join("qwen3-tokenizer").join(asset.file);
                Some((old_copy, PathBuf::new()))
            }
        }
    }
}

fn move_file(old: &Path, new: &Path) {
    if new.exists() || !old.is_file() {
        return;
    }
    if let Some(parent) = new.parent() {
        if fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    if fs::rename(old, new).is_err() && fs::copy(old, new).is_ok() {
        let _ = fs::remove_file(old);
    }
}
