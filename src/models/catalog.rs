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
