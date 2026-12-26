use std::path::PathBuf;

use super::{asset, Role, Store};

impl Store {
    /// Models required for live dictation. The speaker model is only needed
    /// when the voiceprint gate is on; enrollment still asks for it separately.
    pub fn ready_for_dictation(&self, need_speaker: bool, streaming: bool) -> bool {
        self.ready_for_dictation_with(need_speaker, streaming, "sensevoice")
    }

    pub fn ready_for_dictation_with(
        &self,
        need_speaker: bool,
        streaming: bool,
        asr_model: &str,
    ) -> bool {
        if streaming && !self.ready_for_streaming() {
            return false;
        }
        Self::required_for_dictation_with(need_speaker, streaming, asr_model)
            .all(|item| self.is_installed(item))
    }

    pub fn ready_for_qwen3(&self) -> bool {
        super::AsrModel::Qwen3.installed(self)
    }

    /// Directory Qwen3-ASR reads its tokenizer from (vocab.json, merges.txt,
    /// tokenizer_config.json under their canonical names).
    pub fn qwen3_tokenizer_dir(&self) -> PathBuf {
        self.models_dir().join("asr").join("qwen3-tokenizer")
    }

    /// Copy the hashed Qwen3 tokenizer files into a plain directory the
    /// runtime can load. No-op when Qwen3 is not installed.
    pub fn ensure_qwen3_layout(&self) -> anyhow::Result<bool> {
        if !self.ready_for_qwen3() {
            return Ok(false);
        }
        let dir = self.qwen3_tokenizer_dir();
        std::fs::create_dir_all(&dir)?;
        for (role, name) in [
            (Role::Qwen3Vocab, "vocab.json"),
            (Role::Qwen3Merges, "merges.txt"),
            (Role::Qwen3TokenizerConfig, "tokenizer_config.json"),
        ] {
            let source = self.path(asset(role));
            let target = dir.join(name);
            let stale = match (std::fs::metadata(&source), std::fs::metadata(&target)) {
                (Ok(a), Ok(b)) => a.len() != b.len(),
                _ => true,
            };
            if stale {
                std::fs::copy(&source, &target)?;
            }
        }
        Ok(true)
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
        self.missing_for_dictation_with(need_speaker, streaming, "sensevoice")
    }

    pub fn missing_for_dictation_with(
        &self,
        need_speaker: bool,
        streaming: bool,
        asr_model: &str,
    ) -> usize {
        Self::required_for_dictation_with(need_speaker, streaming, asr_model)
            .filter(|item| !self.is_installed(item))
            .count()
    }
}
