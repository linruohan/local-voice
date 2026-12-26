use std::ffi::c_float;

mod config;
mod offsets;
pub(crate) use config::*;
pub(in crate::abi) use offsets::*;

#[repr(C)]
pub struct SpeechSegment {
    pub start: i32,
    pub samples: *mut c_float,
    pub n: i32,
}

pub fn abi_layout_report() -> Vec<(String, usize, usize)> {
    vec![
        (
            "SherpaOnnxOfflineRecognizerConfig".to_string(),
            std::mem::size_of::<RecognizerConfig>(),
            RECOGNIZER_CONFIG_SIZE,
        ),
        (
            "SherpaOnnxVadModelConfig".to_string(),
            std::mem::size_of::<VadConfig>(),
            VAD_CONFIG_SIZE,
        ),
        (
            "SherpaOnnxSpeakerEmbeddingExtractorConfig".to_string(),
            std::mem::size_of::<SpeakerConfig>(),
            SPEAKER_CONFIG_SIZE,
        ),
        (
            "SherpaOnnxSpeechSegment".to_string(),
            std::mem::size_of::<SpeechSegment>(),
            24,
        ),
        (
            "SherpaOnnxOnlineRecognizerConfig".to_string(),
            std::mem::size_of::<OnlineRecognizerConfig>(),
            ONLINE_CONFIG_SIZE,
        ),
    ]
}

pub fn abi_offsets_ok() -> bool {
    let rec = std::mem::size_of::<RecognizerConfig>() == RECOGNIZER_CONFIG_SIZE;
    let vad = std::mem::size_of::<VadConfig>() == VAD_CONFIG_SIZE;
    let speaker = std::mem::size_of::<SpeakerConfig>() == SPEAKER_CONFIG_SIZE;
    let online = std::mem::size_of::<OnlineRecognizerConfig>() == ONLINE_CONFIG_SIZE;
    let segment = std::mem::size_of::<SpeechSegment>() == SEGMENT_SIZE
        && std::mem::offset_of!(SpeechSegment, samples) == SEGMENT_SAMPLES_OFFSET
        && std::mem::offset_of!(SpeechSegment, n) == SEGMENT_N_OFFSET;
    let result = RESULT_TEXT_OFFSET == 0 && RESULT_LANG_OFFSET < RESULT_SIZE;
    rec && vad && speaker && online && segment && result
}
