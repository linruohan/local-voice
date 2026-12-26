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
    Qwen3Conv,
    Qwen3Encoder,
    Qwen3Decoder,
    Qwen3Vocab,
    Qwen3Merges,
    Qwen3TokenizerConfig,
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
            Role::Qwen3Conv => "qwen3-conv",
            Role::Qwen3Encoder => "qwen3-enc",
            Role::Qwen3Decoder => "qwen3-dec",
            Role::Qwen3Vocab => "qwen3-vocab",
            Role::Qwen3Merges => "qwen3-merges",
            Role::Qwen3TokenizerConfig => "qwen3-tokcfg",
        }
    }

    /// Files the runtime requires under their original names inside a plain
    /// directory (Qwen3 tokenizer); every other model file keeps the hash
    /// prefix so two copies can live side by side.
    pub fn keeps_canonical_name(self) -> bool {
        matches!(
            self,
            Role::Qwen3Vocab | Role::Qwen3Merges | Role::Qwen3TokenizerConfig
        )
    }

    pub fn is_qwen3(self) -> bool {
        matches!(
            self,
            Role::Qwen3Conv
                | Role::Qwen3Encoder
                | Role::Qwen3Decoder
                | Role::Qwen3Vocab
                | Role::Qwen3Merges
                | Role::Qwen3TokenizerConfig
        )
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
pub const QWEN3_HF_REPO: &str = "csukuangfj2/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25";
pub const XASR_DIR_NAME: &str =
    "sherpa-onnx-x-asr-480ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05";
/// Earlier streaming zipformer pull. Dictation now uses the X-ASR files.
pub(in crate::models) const UNUSED_HF_REPOS: &[&str] =
    &["csukuangfj__sherpa-onnx-streaming-zipformer-bilingual-zh-en-2023-02-20"];

pub use super::assets::ASSETS;

pub fn asset(role: Role) -> &'static Asset {
    ASSETS
        .iter()
        .find(|asset| asset.role == role)
        .expect("asset table is complete")
}

pub fn local_name(asset: &Asset) -> String {
    format!("{}-{}", &asset.sha256[..16], asset.file)
}
