use std::fs;

use anyhow::Result;

use super::{sha256_file, Asset, Role, Store, ASSETS};

impl Store {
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
    pub(in crate::models) fn adopt_if_valid(&self, asset: &Asset) -> Result<bool> {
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
        Self::required_for_dictation_with(need_speaker, streaming, "sensevoice")
    }

    /// Assets needed for dictation with the selected final ASR model.
    /// `streaming` adds the X-ASR draft model; the final model is always the
    /// selected one (SenseVoice by default, Qwen3-ASR 0.6B optionally).
    pub fn required_for_dictation_with(
        need_speaker: bool,
        streaming: bool,
        asr_model: &str,
    ) -> impl Iterator<Item = &'static Asset> {
        let roles = super::AsrModel::from_id(asr_model).roles();
        ASSETS.iter().filter(move |asset| {
            let draft = streaming
                && matches!(
                    asset.role,
                    Role::StreamEncoder
                        | Role::StreamDecoder
                        | Role::StreamJoiner
                        | Role::StreamTokens
                );
            roles.contains(&asset.role)
                || draft
                || asset.role == Role::Vad
                || (need_speaker && asset.role == Role::Speaker)
        })
    }
}
