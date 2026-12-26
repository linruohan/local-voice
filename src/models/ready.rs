use std::path::PathBuf;

use super::{asset, Role, Store};

impl Store {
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
}
