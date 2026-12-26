use std::ffi::{c_char, c_void};

use super::layout::*;

pub(crate) type FnCreateRecognizer =
    unsafe extern "C" fn(config: *const RecognizerConfig) -> *const c_void;
pub(crate) type FnDestroyRecognizer = unsafe extern "C" fn(recognizer: *const c_void);
pub(crate) type FnCreateOfflineStream =
    unsafe extern "C" fn(recognizer: *const c_void) -> *const c_void;
pub(crate) type FnDestroyOfflineStream = unsafe extern "C" fn(stream: *const c_void);
pub(crate) type FnAcceptWaveformOffline =
    unsafe extern "C" fn(stream: *const c_void, sample_rate: i32, samples: *const f32, n: i32);
pub(crate) type FnDecodeOfflineStream =
    unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void);
pub(crate) type FnGetOfflineStreamResult =
    unsafe extern "C" fn(stream: *const c_void) -> *const c_void;
pub(crate) type FnDestroyOfflineRecognizerResult = unsafe extern "C" fn(result: *const c_void);

pub(crate) type FnCreateVad =
    unsafe extern "C" fn(config: *const VadConfig, buffer_seconds: f32) -> *const c_void;
pub(crate) type FnDestroyVad = unsafe extern "C" fn(vad: *const c_void);
pub(crate) type FnVadAccept = unsafe extern "C" fn(vad: *const c_void, samples: *const f32, n: i32);
pub(crate) type FnVadEmpty = unsafe extern "C" fn(vad: *const c_void) -> i32;
pub(crate) type FnVadDetected = unsafe extern "C" fn(vad: *const c_void) -> i32;
pub(crate) type FnVadPop = unsafe extern "C" fn(vad: *const c_void);
pub(crate) type FnVadFront = unsafe extern "C" fn(vad: *const c_void) -> *const SpeechSegment;
pub(crate) type FnVadFlush = unsafe extern "C" fn(vad: *const c_void);
pub(crate) type FnVadReset = unsafe extern "C" fn(vad: *const c_void);
pub(crate) type FnDestroySegment = unsafe extern "C" fn(segment: *const SpeechSegment);

pub(crate) type FnCreateExtractor =
    unsafe extern "C" fn(config: *const SpeakerConfig) -> *const c_void;
pub(crate) type FnDestroyExtractor = unsafe extern "C" fn(extractor: *const c_void);
pub(crate) type FnExtractorDim = unsafe extern "C" fn(extractor: *const c_void) -> i32;
pub(crate) type FnExtractorStream = unsafe extern "C" fn(extractor: *const c_void) -> *const c_void;
pub(crate) type FnExtractorReady =
    unsafe extern "C" fn(extractor: *const c_void, stream: *const c_void) -> i32;
pub(crate) type FnExtractorCompute =
    unsafe extern "C" fn(extractor: *const c_void, stream: *const c_void) -> *const f32;
pub(crate) type FnDestroyEmbedding = unsafe extern "C" fn(embedding: *const f32);

pub(crate) type FnOnlineAccept =
    unsafe extern "C" fn(stream: *const c_void, sample_rate: i32, samples: *const f32, n: i32);
pub(crate) type FnOnlineFinished = unsafe extern "C" fn(stream: *const c_void);
pub(crate) type FnDestroyOnlineStream = unsafe extern "C" fn(stream: *const c_void);
pub(crate) type FnCreateOnlineRecognizer =
    unsafe extern "C" fn(config: *const OnlineRecognizerConfig) -> *const c_void;
pub(crate) type FnDestroyOnlineRecognizer = unsafe extern "C" fn(recognizer: *const c_void);
pub(crate) type FnCreateOnlineStream =
    unsafe extern "C" fn(recognizer: *const c_void) -> *const c_void;
pub(crate) type FnCreateOnlineStreamWithHotwords =
    unsafe extern "C" fn(recognizer: *const c_void, hotwords: *const c_char) -> *const c_void;
pub(crate) type FnOnlineReady =
    unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void) -> i32;
pub(crate) type FnDecodeOnline =
    unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void);
pub(crate) type FnGetOnlineResult =
    unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void) -> *const c_void;
pub(crate) type FnDestroyOnlineResult = unsafe extern "C" fn(result: *const c_void);
pub(crate) type FnOnlineReset =
    unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void);
pub(crate) type FnOnlineIsEndpoint =
    unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void) -> i32;
pub(crate) type FnVersion = unsafe extern "C" fn() -> *const c_char;
