use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use libloading::Library;

use super::symbols::*;

pub struct Sherpa {
    _lib: Arc<Library>,
    _ort: Arc<Library>,
    pub(crate) create_recognizer: FnCreateRecognizer,
    pub(crate) destroy_recognizer: FnDestroyRecognizer,
    pub(crate) create_stream: FnCreateOfflineStream,
    pub(crate) destroy_stream: FnDestroyOfflineStream,
    pub(crate) accept: FnAcceptWaveformOffline,
    pub(crate) decode: FnDecodeOfflineStream,
    pub(crate) get_result: FnGetOfflineStreamResult,
    pub(crate) destroy_result: FnDestroyOfflineRecognizerResult,
    pub(crate) create_vad: FnCreateVad,
    pub(crate) destroy_vad: FnDestroyVad,
    pub(crate) vad_accept: FnVadAccept,
    pub(crate) vad_empty: FnVadEmpty,
    pub(crate) vad_detected: FnVadDetected,
    pub(crate) vad_pop: FnVadPop,
    pub(crate) vad_front: FnVadFront,
    pub(crate) vad_flush: FnVadFlush,
    pub(crate) vad_reset: FnVadReset,
    pub(crate) destroy_segment: FnDestroySegment,
    pub(crate) create_extractor: FnCreateExtractor,
    pub(crate) destroy_extractor: FnDestroyExtractor,
    pub(crate) extractor_dim: FnExtractorDim,
    pub(crate) extractor_stream: FnExtractorStream,
    pub(crate) extractor_ready: FnExtractorReady,
    pub(crate) extractor_compute: FnExtractorCompute,
    pub(crate) destroy_embedding: FnDestroyEmbedding,
    pub(crate) online_accept: FnOnlineAccept,
    pub(crate) online_finished: FnOnlineFinished,
    pub(crate) destroy_online_stream: FnDestroyOnlineStream,
    pub(crate) create_online_recognizer: FnCreateOnlineRecognizer,
    pub(crate) destroy_online_recognizer: FnDestroyOnlineRecognizer,
    pub(crate) create_online_stream: FnCreateOnlineStream,
    pub(crate) create_online_stream_with_hotwords: Option<FnCreateOnlineStreamWithHotwords>,
    pub(crate) online_ready: FnOnlineReady,
    pub(crate) decode_online: FnDecodeOnline,
    pub(crate) get_online_result: FnGetOnlineResult,
    pub(crate) destroy_online_result: FnDestroyOnlineResult,
    pub(crate) online_reset: FnOnlineReset,
    pub(crate) online_is_endpoint: FnOnlineIsEndpoint,
    pub(crate) version: FnVersion,
}

unsafe impl Send for Sherpa {}
unsafe impl Sync for Sherpa {}

mod load;

impl Sherpa {
    /// Reuse one loaded runtime per library directory so enrollment and the
    /// live session do not map onnxruntime twice.
    pub fn shared(dir: &Path) -> Result<Arc<Self>> {
        static CACHE: Mutex<Option<(PathBuf, Arc<Sherpa>)>> = Mutex::new(None);
        let mut guard = CACHE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((cached, sherpa)) = guard.as_ref() {
            if cached == dir {
                return Ok(Arc::clone(sherpa));
            }
        }
        let sherpa = Arc::new(Self::load(dir)?);
        *guard = Some((dir.to_path_buf(), Arc::clone(&sherpa)));
        Ok(sherpa)
    }

    pub fn version(&self) -> String {
        unsafe {
            let ptr = (self.version)();
            if ptr.is_null() {
                return "unknown".to_string();
            }
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }
}
