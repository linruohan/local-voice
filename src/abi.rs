use std::ffi::{c_char, c_float, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use libloading::Library;

pub const SAMPLE_RATE: i32 = 16_000;
pub const FEATURE_DIM: i32 = 80;

const RECOGNIZER_CONFIG_SIZE: usize = 608;
const MODEL_TOKENS_OFFSET: usize = 104;
const MODEL_NUM_THREADS_OFFSET: usize = 112;
const MODEL_DEBUG_OFFSET: usize = 116;
const MODEL_PROVIDER_OFFSET: usize = 120;
const SENSE_VOICE_MODEL_OFFSET: usize = 160;
const SENSE_VOICE_LANGUAGE_OFFSET: usize = 168;
const SENSE_VOICE_ITN_OFFSET: usize = 176;
const DECODING_METHOD_OFFSET: usize = 528;

const VAD_CONFIG_SIZE: usize = 88;
const VAD_MODEL_OFFSET: usize = 0;
const VAD_THRESHOLD_OFFSET: usize = 8;
const VAD_MIN_SILENCE_OFFSET: usize = 12;
const VAD_MIN_SPEECH_OFFSET: usize = 16;
const VAD_WINDOW_SIZE_OFFSET: usize = 20;
const VAD_MAX_SPEECH_OFFSET: usize = 24;
const VAD_SAMPLE_RATE_OFFSET: usize = 32;
const VAD_NUM_THREADS_OFFSET: usize = 36;
const VAD_PROVIDER_OFFSET: usize = 40;
const VAD_DEBUG_OFFSET: usize = 48;

const SPEAKER_CONFIG_SIZE: usize = 24;
const SPEAKER_MODEL_OFFSET: usize = 0;
const SPEAKER_NUM_THREADS_OFFSET: usize = 8;
const SPEAKER_DEBUG_OFFSET: usize = 12;
const SPEAKER_PROVIDER_OFFSET: usize = 16;

const ONLINE_CONFIG_SIZE: usize = 272;
const ONLINE_ENCODER_OFFSET: usize = 8;
const ONLINE_DECODER_OFFSET: usize = 16;
const ONLINE_JOINER_OFFSET: usize = 24;
const ONLINE_TOKENS_OFFSET: usize = 56;
const ONLINE_NUM_THREADS_OFFSET: usize = 64;
const ONLINE_PROVIDER_OFFSET: usize = 72;
const ONLINE_DEBUG_OFFSET: usize = 80;
const ONLINE_DECODING_OFFSET: usize = 144;
const ONLINE_MODELING_UNIT_OFFSET: usize = 96;
const ONLINE_BPE_VOCAB_OFFSET: usize = 104;
const ONLINE_MAX_ACTIVE_PATHS_OFFSET: usize = 152;
const ONLINE_ENABLE_ENDPOINT_OFFSET: usize = 156;
const ONLINE_RULE1_OFFSET: usize = 160;
const ONLINE_RULE2_OFFSET: usize = 164;
const ONLINE_RULE3_OFFSET: usize = 168;
const ONLINE_HOTWORDS_SCORE_OFFSET: usize = 184;
const ONLINE_RESULT_TEXT_OFFSET: usize = 0;

const RESULT_TEXT_OFFSET: usize = 0;
const RESULT_LANG_OFFSET: usize = 48;
const RESULT_SIZE: usize = 128;
const SEGMENT_SIZE: usize = 24;
const SEGMENT_SAMPLES_OFFSET: usize = 8;
const SEGMENT_N_OFFSET: usize = 16;

#[repr(C, align(8))]
struct RecognizerConfig([u8; RECOGNIZER_CONFIG_SIZE]);

#[repr(C, align(8))]
struct VadConfig([u8; VAD_CONFIG_SIZE]);

#[repr(C, align(8))]
struct SpeakerConfig([u8; SPEAKER_CONFIG_SIZE]);

impl RecognizerConfig {
    fn zeroed() -> Self {
        Self([0u8; RECOGNIZER_CONFIG_SIZE])
    }

    fn feat(&mut self, sample_rate: i32, feature_dim: i32) {
        self.set_i32(0, sample_rate);
        self.set_i32(4, feature_dim);
    }

    fn set_i32(&mut self, offset: usize, value: i32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut i32;
            ptr::write_unaligned(slot, value);
        }
    }

    fn set_ptr(&mut self, offset: usize, value: *const c_char) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut *const c_char;
            ptr::write_unaligned(slot, value);
        }
    }
}

impl VadConfig {
    fn zeroed() -> Self {
        Self([0u8; VAD_CONFIG_SIZE])
    }

    fn set_f32(&mut self, offset: usize, value: f32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut f32;
            ptr::write_unaligned(slot, value);
        }
    }

    fn set_i32(&mut self, offset: usize, value: i32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut i32;
            ptr::write_unaligned(slot, value);
        }
    }

    fn set_ptr(&mut self, offset: usize, value: *const c_char) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut *const c_char;
            ptr::write_unaligned(slot, value);
        }
    }
}

#[repr(C, align(8))]
struct OnlineRecognizerConfig([u8; ONLINE_CONFIG_SIZE]);

impl OnlineRecognizerConfig {
    fn zeroed() -> Self {
        Self([0u8; ONLINE_CONFIG_SIZE])
    }

    fn feat(&mut self, sample_rate: i32, feature_dim: i32) {
        self.set_i32(0, sample_rate);
        self.set_i32(4, feature_dim);
    }

    fn set_i32(&mut self, offset: usize, value: i32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut i32;
            ptr::write_unaligned(slot, value);
        }
    }

    fn set_ptr(&mut self, offset: usize, value: *const c_char) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut *const c_char;
            ptr::write_unaligned(slot, value);
        }
    }

    fn set_f32(&mut self, offset: usize, value: f32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut f32;
            ptr::write_unaligned(slot, value);
        }
    }
}

impl SpeakerConfig {
    fn zeroed() -> Self {
        Self([0u8; SPEAKER_CONFIG_SIZE])
    }

    fn set_i32(&mut self, offset: usize, value: i32) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut i32;
            ptr::write_unaligned(slot, value);
        }
    }

    fn set_ptr(&mut self, offset: usize, value: *const c_char) {
        unsafe {
            let slot = self.0.as_mut_ptr().add(offset) as *mut *const c_char;
            ptr::write_unaligned(slot, value);
        }
    }
}

#[repr(C)]
pub struct SpeechSegment {
    pub start: i32,
    pub samples: *mut c_float,
    pub n: i32,
}

type FnCreateRecognizer = unsafe extern "C" fn(config: *const RecognizerConfig) -> *const c_void;
type FnDestroyRecognizer = unsafe extern "C" fn(recognizer: *const c_void);
type FnCreateOfflineStream = unsafe extern "C" fn(recognizer: *const c_void) -> *const c_void;
type FnDestroyOfflineStream = unsafe extern "C" fn(stream: *const c_void);
type FnAcceptWaveformOffline =
    unsafe extern "C" fn(stream: *const c_void, sample_rate: i32, samples: *const f32, n: i32);
type FnDecodeOfflineStream = unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void);
type FnGetOfflineStreamResult = unsafe extern "C" fn(stream: *const c_void) -> *const c_void;
type FnDestroyOfflineRecognizerResult = unsafe extern "C" fn(result: *const c_void);

type FnCreateVad =
    unsafe extern "C" fn(config: *const VadConfig, buffer_seconds: f32) -> *const c_void;
type FnDestroyVad = unsafe extern "C" fn(vad: *const c_void);
type FnVadAccept = unsafe extern "C" fn(vad: *const c_void, samples: *const f32, n: i32);
type FnVadEmpty = unsafe extern "C" fn(vad: *const c_void) -> i32;
type FnVadDetected = unsafe extern "C" fn(vad: *const c_void) -> i32;
type FnVadPop = unsafe extern "C" fn(vad: *const c_void);
type FnVadFront = unsafe extern "C" fn(vad: *const c_void) -> *const SpeechSegment;
type FnVadFlush = unsafe extern "C" fn(vad: *const c_void);
type FnVadReset = unsafe extern "C" fn(vad: *const c_void);
type FnDestroySegment = unsafe extern "C" fn(segment: *const SpeechSegment);

type FnCreateExtractor = unsafe extern "C" fn(config: *const SpeakerConfig) -> *const c_void;
type FnDestroyExtractor = unsafe extern "C" fn(extractor: *const c_void);
type FnExtractorDim = unsafe extern "C" fn(extractor: *const c_void) -> i32;
type FnExtractorStream = unsafe extern "C" fn(extractor: *const c_void) -> *const c_void;
type FnExtractorReady =
    unsafe extern "C" fn(extractor: *const c_void, stream: *const c_void) -> i32;
type FnExtractorCompute =
    unsafe extern "C" fn(extractor: *const c_void, stream: *const c_void) -> *const f32;
type FnDestroyEmbedding = unsafe extern "C" fn(embedding: *const f32);

type FnOnlineAccept =
    unsafe extern "C" fn(stream: *const c_void, sample_rate: i32, samples: *const f32, n: i32);
type FnOnlineFinished = unsafe extern "C" fn(stream: *const c_void);
type FnDestroyOnlineStream = unsafe extern "C" fn(stream: *const c_void);
type FnCreateOnlineRecognizer =
    unsafe extern "C" fn(config: *const OnlineRecognizerConfig) -> *const c_void;
type FnDestroyOnlineRecognizer = unsafe extern "C" fn(recognizer: *const c_void);
type FnCreateOnlineStream = unsafe extern "C" fn(recognizer: *const c_void) -> *const c_void;
type FnCreateOnlineStreamWithHotwords =
    unsafe extern "C" fn(recognizer: *const c_void, hotwords: *const c_char) -> *const c_void;
type FnOnlineReady = unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void) -> i32;
type FnDecodeOnline = unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void);
type FnGetOnlineResult =
    unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void) -> *const c_void;
type FnDestroyOnlineResult = unsafe extern "C" fn(result: *const c_void);
type FnOnlineReset = unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void);
type FnOnlineIsEndpoint =
    unsafe extern "C" fn(recognizer: *const c_void, stream: *const c_void) -> i32;
type FnVersion = unsafe extern "C" fn() -> *const c_char;

pub struct Sherpa {
    _lib: Arc<Library>,
    _ort: Arc<Library>,
    create_recognizer: FnCreateRecognizer,
    destroy_recognizer: FnDestroyRecognizer,
    create_stream: FnCreateOfflineStream,
    destroy_stream: FnDestroyOfflineStream,
    accept: FnAcceptWaveformOffline,
    decode: FnDecodeOfflineStream,
    get_result: FnGetOfflineStreamResult,
    destroy_result: FnDestroyOfflineRecognizerResult,
    create_vad: FnCreateVad,
    destroy_vad: FnDestroyVad,
    vad_accept: FnVadAccept,
    vad_empty: FnVadEmpty,
    vad_detected: FnVadDetected,
    vad_pop: FnVadPop,
    vad_front: FnVadFront,
    vad_flush: FnVadFlush,
    vad_reset: FnVadReset,
    destroy_segment: FnDestroySegment,
    create_extractor: FnCreateExtractor,
    destroy_extractor: FnDestroyExtractor,
    extractor_dim: FnExtractorDim,
    extractor_stream: FnExtractorStream,
    extractor_ready: FnExtractorReady,
    extractor_compute: FnExtractorCompute,
    destroy_embedding: FnDestroyEmbedding,
    online_accept: FnOnlineAccept,
    online_finished: FnOnlineFinished,
    destroy_online_stream: FnDestroyOnlineStream,
    create_online_recognizer: FnCreateOnlineRecognizer,
    destroy_online_recognizer: FnDestroyOnlineRecognizer,
    create_online_stream: FnCreateOnlineStream,
    create_online_stream_with_hotwords: Option<FnCreateOnlineStreamWithHotwords>,
    online_ready: FnOnlineReady,
    decode_online: FnDecodeOnline,
    get_online_result: FnGetOnlineResult,
    destroy_online_result: FnDestroyOnlineResult,
    online_reset: FnOnlineReset,
    online_is_endpoint: FnOnlineIsEndpoint,
    version: FnVersion,
}

unsafe impl Send for Sherpa {}
unsafe impl Sync for Sherpa {}

pub fn dll_names() -> [&'static str; 2] {
    ["sherpa-onnx-c-api.dll", "onnxruntime.dll"]
}

pub fn resolve_lib_dir(explicit: Option<&Path>) -> Result<PathBuf> {
    let mut tried: Vec<PathBuf> = Vec::new();

    if let Some(dir) = explicit {
        if dir.join("sherpa-onnx-c-api.dll").is_file() {
            return Ok(dir.to_path_buf());
        }
        tried.push(dir.to_path_buf());
    }

    if let Ok(env) = std::env::var("SHERPA_ONNX_LIB_DIR") {
        let dir = PathBuf::from(env);
        if dir.join("sherpa-onnx-c-api.dll").is_file() {
            return Ok(dir);
        }
        tried.push(dir);
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for candidate in [
                dir.join("libs"),
                dir.join("..").join("libs"),
                dir.join("..").join("..").join("libs"),
                dir.to_path_buf(),
            ] {
                if candidate.join("sherpa-onnx-c-api.dll").is_file() {
                    return Ok(candidate);
                }
                tried.push(candidate);
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let dir = cwd.join("libs");
        if dir.join("sherpa-onnx-c-api.dll").is_file() {
            return Ok(dir);
        }
        tried.push(dir);
    }

    let rendered = tried
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");

    bail!(
        "sherpa-onnx-c-api.dll not found; pass --lib-dir, set SHERPA_ONNX_LIB_DIR, or place the DLLs in ./libs. Tried: {rendered}"
    )
}

impl Sherpa {
    pub fn load(dir: &Path) -> Result<Self> {
        for name in dll_names() {
            let path = dir.join(name);
            if !path.is_file() {
                bail!("missing {} in {}", name, dir.display());
            }
        }

        prefer_dll_dir(dir)?;

        let ort_path = dir.join("onnxruntime.dll");
        let ort = unsafe { Library::new(&ort_path) }
            .with_context(|| format!("failed to load {}", ort_path.display()))?;

        let lib_path = dir.join("sherpa-onnx-c-api.dll");
        let lib = unsafe { Library::new(&lib_path) }
            .with_context(|| format!("failed to load {}", lib_path.display()))?;

        unsafe {
            let create_recognizer = *lib
                .get::<FnCreateRecognizer>(b"SherpaOnnxCreateOfflineRecognizer\0")
                .context("symbol SherpaOnnxCreateOfflineRecognizer missing")?;
            let destroy_recognizer = *lib
                .get::<FnDestroyRecognizer>(b"SherpaOnnxDestroyOfflineRecognizer\0")
                .context("symbol SherpaOnnxDestroyOfflineRecognizer missing")?;
            let create_stream = *lib
                .get::<FnCreateOfflineStream>(b"SherpaOnnxCreateOfflineStream\0")
                .context("symbol SherpaOnnxCreateOfflineStream missing")?;
            let destroy_stream = *lib
                .get::<FnDestroyOfflineStream>(b"SherpaOnnxDestroyOfflineStream\0")
                .context("symbol SherpaOnnxDestroyOfflineStream missing")?;
            let accept = *lib
                .get::<FnAcceptWaveformOffline>(b"SherpaOnnxAcceptWaveformOffline\0")
                .context("symbol SherpaOnnxAcceptWaveformOffline missing")?;
            let decode = *lib
                .get::<FnDecodeOfflineStream>(b"SherpaOnnxDecodeOfflineStream\0")
                .context("symbol SherpaOnnxDecodeOfflineStream missing")?;
            let get_result = *lib
                .get::<FnGetOfflineStreamResult>(b"SherpaOnnxGetOfflineStreamResult\0")
                .context("symbol SherpaOnnxGetOfflineStreamResult missing")?;
            let destroy_result = *lib
                .get::<FnDestroyOfflineRecognizerResult>(
                    b"SherpaOnnxDestroyOfflineRecognizerResult\0",
                )
                .context("symbol SherpaOnnxDestroyOfflineRecognizerResult missing")?;
            let create_vad = *lib
                .get::<FnCreateVad>(b"SherpaOnnxCreateVoiceActivityDetector\0")
                .context("symbol SherpaOnnxCreateVoiceActivityDetector missing")?;
            let destroy_vad = *lib
                .get::<FnDestroyVad>(b"SherpaOnnxDestroyVoiceActivityDetector\0")
                .context("symbol SherpaOnnxDestroyVoiceActivityDetector missing")?;
            let vad_accept = *lib
                .get::<FnVadAccept>(b"SherpaOnnxVoiceActivityDetectorAcceptWaveform\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorAcceptWaveform missing")?;
            let vad_empty = *lib
                .get::<FnVadEmpty>(b"SherpaOnnxVoiceActivityDetectorEmpty\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorEmpty missing")?;
            let vad_detected = *lib
                .get::<FnVadDetected>(b"SherpaOnnxVoiceActivityDetectorDetected\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorDetected missing")?;
            let vad_pop = *lib
                .get::<FnVadPop>(b"SherpaOnnxVoiceActivityDetectorPop\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorPop missing")?;
            let vad_front = *lib
                .get::<FnVadFront>(b"SherpaOnnxVoiceActivityDetectorFront\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorFront missing")?;
            let vad_flush = *lib
                .get::<FnVadFlush>(b"SherpaOnnxVoiceActivityDetectorFlush\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorFlush missing")?;
            let vad_reset = *lib
                .get::<FnVadReset>(b"SherpaOnnxVoiceActivityDetectorReset\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorReset missing")?;
            let destroy_segment = *lib
                .get::<FnDestroySegment>(b"SherpaOnnxDestroySpeechSegment\0")
                .context("symbol SherpaOnnxDestroySpeechSegment missing")?;
            let create_extractor = *lib
                .get::<FnCreateExtractor>(b"SherpaOnnxCreateSpeakerEmbeddingExtractor\0")
                .context("symbol SherpaOnnxCreateSpeakerEmbeddingExtractor missing")?;
            let destroy_extractor = *lib
                .get::<FnDestroyExtractor>(b"SherpaOnnxDestroySpeakerEmbeddingExtractor\0")
                .context("symbol SherpaOnnxDestroySpeakerEmbeddingExtractor missing")?;
            let extractor_dim = *lib
                .get::<FnExtractorDim>(b"SherpaOnnxSpeakerEmbeddingExtractorDim\0")
                .context("symbol SherpaOnnxSpeakerEmbeddingExtractorDim missing")?;
            let extractor_stream = *lib
                .get::<FnExtractorStream>(b"SherpaOnnxSpeakerEmbeddingExtractorCreateStream\0")
                .context("symbol SherpaOnnxSpeakerEmbeddingExtractorCreateStream missing")?;
            let extractor_ready = *lib
                .get::<FnExtractorReady>(b"SherpaOnnxSpeakerEmbeddingExtractorIsReady\0")
                .context("symbol SherpaOnnxSpeakerEmbeddingExtractorIsReady missing")?;
            let extractor_compute = *lib
                .get::<FnExtractorCompute>(b"SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding\0")
                .context("symbol SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding missing")?;
            let destroy_embedding = *lib
                .get::<FnDestroyEmbedding>(b"SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding\0")
                .context("symbol SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding missing")?;
            let online_accept = *lib
                .get::<FnOnlineAccept>(b"SherpaOnnxOnlineStreamAcceptWaveform\0")
                .context("symbol SherpaOnnxOnlineStreamAcceptWaveform missing")?;
            let online_finished = *lib
                .get::<FnOnlineFinished>(b"SherpaOnnxOnlineStreamInputFinished\0")
                .context("symbol SherpaOnnxOnlineStreamInputFinished missing")?;
            let destroy_online_stream = *lib
                .get::<FnDestroyOnlineStream>(b"SherpaOnnxDestroyOnlineStream\0")
                .context("symbol SherpaOnnxDestroyOnlineStream missing")?;
            let create_online_recognizer = *lib
                .get::<FnCreateOnlineRecognizer>(b"SherpaOnnxCreateOnlineRecognizer\0")
                .context("symbol SherpaOnnxCreateOnlineRecognizer missing")?;
            let destroy_online_recognizer = *lib
                .get::<FnDestroyOnlineRecognizer>(b"SherpaOnnxDestroyOnlineRecognizer\0")
                .context("symbol SherpaOnnxDestroyOnlineRecognizer missing")?;
            let create_online_stream = *lib
                .get::<FnCreateOnlineStream>(b"SherpaOnnxCreateOnlineStream\0")
                .context("symbol SherpaOnnxCreateOnlineStream missing")?;
            let create_online_stream_with_hotwords = lib
                .get::<FnCreateOnlineStreamWithHotwords>(
                    b"SherpaOnnxCreateOnlineStreamWithHotwords\0",
                )
                .ok()
                .map(|symbol| *symbol);
            let online_ready = *lib
                .get::<FnOnlineReady>(b"SherpaOnnxIsOnlineStreamReady\0")
                .context("symbol SherpaOnnxIsOnlineStreamReady missing")?;
            let decode_online = *lib
                .get::<FnDecodeOnline>(b"SherpaOnnxDecodeOnlineStream\0")
                .context("symbol SherpaOnnxDecodeOnlineStream missing")?;
            let get_online_result = *lib
                .get::<FnGetOnlineResult>(b"SherpaOnnxGetOnlineStreamResult\0")
                .context("symbol SherpaOnnxGetOnlineStreamResult missing")?;
            let destroy_online_result = *lib
                .get::<FnDestroyOnlineResult>(b"SherpaOnnxDestroyOnlineRecognizerResult\0")
                .context("symbol SherpaOnnxDestroyOnlineRecognizerResult missing")?;
            let online_reset = *lib
                .get::<FnOnlineReset>(b"SherpaOnnxOnlineStreamReset\0")
                .context("symbol SherpaOnnxOnlineStreamReset missing")?;
            let online_is_endpoint = *lib
                .get::<FnOnlineIsEndpoint>(b"SherpaOnnxOnlineStreamIsEndpoint\0")
                .context("symbol SherpaOnnxOnlineStreamIsEndpoint missing")?;
            let version = *lib
                .get::<FnVersion>(b"SherpaOnnxGetVersionStr\0")
                .context("symbol SherpaOnnxGetVersionStr missing")?;

            Ok(Self {
                _lib: Arc::new(lib),
                _ort: Arc::new(ort),
                create_recognizer,
                destroy_recognizer,
                create_stream,
                destroy_stream,
                accept,
                decode,
                get_result,
                destroy_result,
                create_vad,
                destroy_vad,
                vad_accept,
                vad_empty,
                vad_detected,
                vad_pop,
                vad_front,
                vad_flush,
                vad_reset,
                destroy_segment,
                create_extractor,
                destroy_extractor,
                extractor_dim,
                extractor_stream,
                extractor_ready,
                extractor_compute,
                destroy_embedding,
                online_accept,
                online_finished,
                destroy_online_stream,
                create_online_recognizer,
                destroy_online_recognizer,
                create_online_stream,
                create_online_stream_with_hotwords,
                online_ready,
                decode_online,
                get_online_result,
                destroy_online_result,
                online_reset,
                online_is_endpoint,
                version,
            })
        }
    }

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

pub struct Recognizer {
    sherpa: Arc<Sherpa>,
    ptr: *const c_void,
}

unsafe impl Send for Recognizer {}

impl Recognizer {
    pub fn new(
        sherpa: &Arc<Sherpa>,
        model: &Path,
        tokens: &Path,
        language: Option<&str>,
        num_threads: i32,
    ) -> Result<Self> {
        let model_c = cstring_path(model)?;
        let tokens_c = cstring_path(tokens)?;
        let language_c = match language {
            Some(value) if !value.is_empty() => Some(CString::new(value)?),
            _ => None,
        };
        let provider_c = CString::new("cpu")?;
        let decoding_c = CString::new("greedy_search")?;

        let mut config = RecognizerConfig::zeroed();
        config.feat(SAMPLE_RATE, FEATURE_DIM);
        config.set_ptr(MODEL_TOKENS_OFFSET, tokens_c.as_ptr());
        config.set_i32(MODEL_NUM_THREADS_OFFSET, num_threads.max(1));
        config.set_i32(MODEL_DEBUG_OFFSET, 0);
        config.set_ptr(MODEL_PROVIDER_OFFSET, provider_c.as_ptr());
        config.set_ptr(SENSE_VOICE_MODEL_OFFSET, model_c.as_ptr());
        config.set_ptr(
            SENSE_VOICE_LANGUAGE_OFFSET,
            language_c
                .as_ref()
                .map(|value| value.as_ptr())
                .unwrap_or(ptr::null()),
        );
        config.set_i32(SENSE_VOICE_ITN_OFFSET, 1);
        config.set_ptr(DECODING_METHOD_OFFSET, decoding_c.as_ptr());

        let ptr = unsafe { (sherpa.create_recognizer)(&config) };
        if ptr.is_null() {
            bail!(
                "failed to create offline recognizer (model {}, tokens {})",
                model.display(),
                tokens.display()
            );
        }

        Ok(Self {
            sherpa: Arc::clone(sherpa),
            ptr,
        })
    }

    pub fn transcribe(&self, samples: &[f32], sample_rate: i32) -> Result<Transcription> {
        if samples.is_empty() {
            return Ok(Transcription {
                text: String::new(),
                lang: None,
            });
        }

        let stream = unsafe { (self.sherpa.create_stream)(self.ptr) };
        if stream.is_null() {
            bail!("failed to create offline stream");
        }

        unsafe {
            (self.sherpa.accept)(stream, sample_rate, samples.as_ptr(), samples.len() as i32);
            (self.sherpa.decode)(self.ptr, stream);

            let raw = (self.sherpa.get_result)(stream);
            let transcription = if raw.is_null() {
                Transcription {
                    text: String::new(),
                    lang: None,
                }
            } else {
                let text = read_c_string_at(raw, RESULT_TEXT_OFFSET);
                let lang = read_c_string_at(raw, RESULT_LANG_OFFSET);
                (self.sherpa.destroy_result)(raw);
                Transcription {
                    text,
                    lang: normalize_tag(&lang),
                }
            };

            (self.sherpa.destroy_stream)(stream);
            Ok(transcription)
        }
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.sherpa.destroy_recognizer)(self.ptr) };
            self.ptr = ptr::null();
        }
    }
}

/// Streaming Zipformer transducer (X-ASR). One recognizer can create many
/// streams; dictation keeps a single stream and resets it between utterances.
pub struct OnlineRecognizer {
    sherpa: Arc<Sherpa>,
    ptr: *const c_void,
    hotwords_enabled: bool,
}

unsafe impl Send for OnlineRecognizer {}

impl OnlineRecognizer {
    pub fn new(
        sherpa: &Arc<Sherpa>,
        encoder: &Path,
        decoder: &Path,
        joiner: &Path,
        tokens: &Path,
        num_threads: i32,
    ) -> Result<Self> {
        Self::with_hotwords(
            sherpa,
            encoder,
            decoder,
            joiner,
            tokens,
            num_threads,
            None,
            1.5,
        )
    }

    pub fn with_hotwords(
        sherpa: &Arc<Sherpa>,
        encoder: &Path,
        decoder: &Path,
        joiner: &Path,
        tokens: &Path,
        num_threads: i32,
        bpe_vocab: Option<&Path>,
        hotword_score: f32,
    ) -> Result<Self> {
        let encoder_c = cstring_path(encoder)?;
        let decoder_c = cstring_path(decoder)?;
        let joiner_c = cstring_path(joiner)?;
        let tokens_c = cstring_path(tokens)?;
        let provider_c = CString::new("cpu")?;
        let greedy_c = CString::new("greedy_search")?;
        let beam_c = CString::new("modified_beam_search")?;
        let modeling_c = CString::new("bpe")?;
        let vocab_c = match bpe_vocab {
            Some(path) => Some(cstring_path(path)?),
            None => None,
        };
        let hotwords_enabled = vocab_c.is_some();

        let mut config = OnlineRecognizerConfig::zeroed();
        config.feat(SAMPLE_RATE, FEATURE_DIM);
        config.set_ptr(ONLINE_ENCODER_OFFSET, encoder_c.as_ptr());
        config.set_ptr(ONLINE_DECODER_OFFSET, decoder_c.as_ptr());
        config.set_ptr(ONLINE_JOINER_OFFSET, joiner_c.as_ptr());
        config.set_ptr(ONLINE_TOKENS_OFFSET, tokens_c.as_ptr());
        config.set_i32(ONLINE_NUM_THREADS_OFFSET, num_threads.max(1));
        config.set_i32(ONLINE_DEBUG_OFFSET, 0);
        config.set_ptr(ONLINE_PROVIDER_OFFSET, provider_c.as_ptr());
        if let Some(vocab) = &vocab_c {
            config.set_ptr(ONLINE_MODELING_UNIT_OFFSET, modeling_c.as_ptr());
            config.set_ptr(ONLINE_BPE_VOCAB_OFFSET, vocab.as_ptr());
            config.set_ptr(ONLINE_DECODING_OFFSET, beam_c.as_ptr());
            config.set_i32(ONLINE_MAX_ACTIVE_PATHS_OFFSET, 4);
            config.set_f32(ONLINE_HOTWORDS_SCORE_OFFSET, hotword_score.clamp(0.1, 5.0));
        } else {
            config.set_ptr(ONLINE_DECODING_OFFSET, greedy_c.as_ptr());
        }
        config.set_i32(ONLINE_ENABLE_ENDPOINT_OFFSET, 1);
        config.set_f32(ONLINE_RULE1_OFFSET, 2.4);
        config.set_f32(ONLINE_RULE2_OFFSET, 1.2);
        config.set_f32(ONLINE_RULE3_OFFSET, 20.0);

        let ptr = unsafe { (sherpa.create_online_recognizer)(&config) };
        if ptr.is_null() {
            bail!(
                "failed to create online recognizer (encoder {}, decoder {}, joiner {}, tokens {})",
                encoder.display(),
                decoder.display(),
                joiner.display(),
                tokens.display()
            );
        }

        Ok(Self {
            sherpa: Arc::clone(sherpa),
            ptr,
            hotwords_enabled,
        })
    }

    pub fn create_stream(&self) -> Result<OnlineStream> {
        self.create_stream_with_hotwords(&[])
    }

    pub fn create_stream_with_hotwords(&self, hotwords: &[String]) -> Result<OnlineStream> {
        let joined = hotwords
            .iter()
            .map(|word| word.trim())
            .filter(|word| word.chars().count() > 1)
            .collect::<Vec<_>>()
            .join("/");
        let stream = if self.hotwords_enabled && !joined.is_empty() {
            if let Some(create) = self.sherpa.create_online_stream_with_hotwords {
                let hotwords_c = CString::new(joined)?;
                unsafe { create(self.ptr, hotwords_c.as_ptr()) }
            } else {
                unsafe { (self.sherpa.create_online_stream)(self.ptr) }
            }
        } else {
            unsafe { (self.sherpa.create_online_stream)(self.ptr) }
        };
        if stream.is_null() {
            bail!("failed to create online stream");
        }
        Ok(OnlineStream {
            sherpa: Arc::clone(&self.sherpa),
            recognizer: self.ptr,
            ptr: stream,
        })
    }
}

impl Drop for OnlineRecognizer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.sherpa.destroy_online_recognizer)(self.ptr) };
            self.ptr = ptr::null();
        }
    }
}

pub struct OnlineStream {
    sherpa: Arc<Sherpa>,
    recognizer: *const c_void,
    ptr: *const c_void,
}

unsafe impl Send for OnlineStream {}

impl OnlineStream {
    pub fn accept(&self, samples: &[f32], sample_rate: i32) {
        if samples.is_empty() || self.ptr.is_null() {
            return;
        }
        unsafe {
            (self.sherpa.online_accept)(
                self.ptr,
                sample_rate,
                samples.as_ptr(),
                samples.len() as i32,
            );
        }
    }

    pub fn decode_ready(&self) {
        if self.ptr.is_null() {
            return;
        }
        unsafe {
            while (self.sherpa.online_ready)(self.recognizer, self.ptr) != 0 {
                (self.sherpa.decode_online)(self.recognizer, self.ptr);
            }
        }
    }

    pub fn text(&self) -> String {
        if self.ptr.is_null() {
            return String::new();
        }
        unsafe {
            let raw = (self.sherpa.get_online_result)(self.recognizer, self.ptr);
            if raw.is_null() {
                return String::new();
            }
            let text = read_c_string_at(raw, ONLINE_RESULT_TEXT_OFFSET);
            (self.sherpa.destroy_online_result)(raw);
            text
        }
    }

    pub fn finish(&self) {
        if self.ptr.is_null() {
            return;
        }
        unsafe { (self.sherpa.online_finished)(self.ptr) };
        self.decode_ready();
    }

    pub fn reset(&self) {
        if self.ptr.is_null() {
            return;
        }
        unsafe { (self.sherpa.online_reset)(self.recognizer, self.ptr) };
    }

    pub fn is_endpoint(&self) -> bool {
        if self.ptr.is_null() {
            return false;
        }
        unsafe { (self.sherpa.online_is_endpoint)(self.recognizer, self.ptr) != 0 }
    }
}

impl Drop for OnlineStream {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.sherpa.destroy_online_stream)(self.ptr) };
            self.ptr = ptr::null();
        }
    }
}

fn normalize_tag(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let stripped = trimmed
        .trim_start_matches("<|")
        .trim_end_matches("|>")
        .trim();
    let cleaned = stripped.replace("<|", "").replace("|>", "");
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

pub struct Transcription {
    pub text: String,
    pub lang: Option<String>,
}

pub struct Vad {
    sherpa: Arc<Sherpa>,
    ptr: *const c_void,
    window: usize,
    pending: Mutex<Vec<f32>>,
}

/// sherpa-onnx 1.13.8 advances the VAD state machine once per AcceptWaveform
/// call and ORs every window in that call into a single speech flag. Feeding
/// anything other than one model window therefore shifts segment boundaries.
/// Keep leftovers here and only hand the detector full windows.
fn take_full_windows(pending: &mut Vec<f32>, window: usize, mut on_window: impl FnMut(&[f32])) {
    if window == 0 {
        pending.clear();
        return;
    }
    let mut offset = 0;
    while offset + window <= pending.len() {
        on_window(&pending[offset..offset + window]);
        offset += window;
    }
    if offset > 0 {
        pending.drain(..offset);
    }
}

fn pad_window(pending: &mut Vec<f32>, window: usize) -> bool {
    if pending.is_empty() || window == 0 {
        pending.clear();
        return false;
    }
    pending.resize(window, 0.0);
    true
}

/// Tuning for the silero voice activity detector, grouped so call sites stay
/// readable; see `pipeline::VAD_PARAMS` for the values the app uses.
#[derive(Debug, Clone, Copy)]
pub struct VadParams {
    pub threshold: f32,
    pub min_silence: f32,
    pub min_speech: f32,
    pub max_speech: f32,
    pub window_size: i32,
    pub buffer_seconds: f32,
}

impl Vad {
    pub fn new(sherpa: &Arc<Sherpa>, model: &Path, params: VadParams) -> Result<Self> {
        let model_c = cstring_path(model)?;
        let provider_c = CString::new("cpu")?;

        let mut config = VadConfig::zeroed();
        config.set_ptr(VAD_MODEL_OFFSET, model_c.as_ptr());
        config.set_f32(VAD_THRESHOLD_OFFSET, params.threshold);
        config.set_f32(VAD_MIN_SILENCE_OFFSET, params.min_silence);
        config.set_f32(VAD_MIN_SPEECH_OFFSET, params.min_speech);
        config.set_i32(VAD_WINDOW_SIZE_OFFSET, params.window_size);
        config.set_f32(VAD_MAX_SPEECH_OFFSET, params.max_speech);
        config.set_i32(VAD_SAMPLE_RATE_OFFSET, SAMPLE_RATE);
        config.set_i32(VAD_NUM_THREADS_OFFSET, 1);
        config.set_ptr(VAD_PROVIDER_OFFSET, provider_c.as_ptr());
        config.set_i32(VAD_DEBUG_OFFSET, 0);

        let ptr = unsafe { (sherpa.create_vad)(&config, params.buffer_seconds) };
        if ptr.is_null() {
            bail!(
                "failed to create voice activity detector ({})",
                model.display()
            );
        }

        let window = params.window_size.max(1) as usize;
        Ok(Self {
            sherpa: Arc::clone(sherpa),
            ptr,
            window,
            pending: Mutex::new(Vec::with_capacity(window)),
        })
    }

    pub fn accept(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.extend_from_slice(samples);
        let ptr = self.ptr;
        let accept = self.sherpa.vad_accept;
        take_full_windows(&mut pending, self.window, |window| unsafe {
            accept(ptr, window.as_ptr(), window.len() as i32);
        });
    }

    pub fn is_empty(&self) -> bool {
        unsafe { (self.sherpa.vad_empty)(self.ptr) != 0 }
    }

    pub fn detected(&self) -> bool {
        unsafe { (self.sherpa.vad_detected)(self.ptr) != 0 }
    }

    pub fn front(&self) -> Option<Segment> {
        let raw = unsafe { (self.sherpa.vad_front)(self.ptr) };
        if raw.is_null() {
            return None;
        }
        unsafe {
            let segment = &*raw;
            let count = segment.n.max(0) as usize;
            let samples = if count == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(segment.samples, count).to_vec()
            };
            let start = segment.start;
            (self.sherpa.destroy_segment)(raw);
            Some(Segment { start, samples })
        }
    }

    pub fn pop(&self) {
        unsafe { (self.sherpa.vad_pop)(self.ptr) };
    }

    pub fn flush(&self) {
        {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            // 1.13.8 Flush() emits the open segment from processed windows and
            // drops whatever is still sitting in the detector's leftover
            // buffer. Pad the tail so the last syllable is classified.
            if pad_window(&mut pending, self.window) {
                unsafe {
                    (self.sherpa.vad_accept)(self.ptr, pending.as_ptr(), pending.len() as i32)
                };
                pending.clear();
            }
        }
        unsafe { (self.sherpa.vad_flush)(self.ptr) };
    }

    pub fn reset(&self) {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        unsafe { (self.sherpa.vad_reset)(self.ptr) };
    }
}

impl Drop for Vad {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.sherpa.destroy_vad)(self.ptr) };
            self.ptr = ptr::null();
        }
    }
}

pub struct Segment {
    pub start: i32,
    pub samples: Vec<f32>,
}

pub struct SpeakerExtractor {
    sherpa: Arc<Sherpa>,
    ptr: *const c_void,
}

// The extractor is owned and used by a single recognition thread, same
// lifecycle guarantee as `Recognizer`.
unsafe impl Send for SpeakerExtractor {}

impl SpeakerExtractor {
    pub fn new(sherpa: &Arc<Sherpa>, model: &Path) -> Result<Self> {
        let model_c = cstring_path(model)?;
        let provider_c = CString::new("cpu")?;

        let mut config = SpeakerConfig::zeroed();
        config.set_ptr(SPEAKER_MODEL_OFFSET, model_c.as_ptr());
        config.set_i32(SPEAKER_NUM_THREADS_OFFSET, 1);
        config.set_i32(SPEAKER_DEBUG_OFFSET, 0);
        config.set_ptr(SPEAKER_PROVIDER_OFFSET, provider_c.as_ptr());

        let ptr = unsafe { (sherpa.create_extractor)(&config) };
        if ptr.is_null() {
            bail!(
                "failed to create speaker embedding extractor ({})",
                model.display()
            );
        }

        Ok(Self {
            sherpa: Arc::clone(sherpa),
            ptr,
        })
    }

    pub fn dim(&self) -> usize {
        unsafe { (self.sherpa.extractor_dim)(self.ptr).max(0) as usize }
    }

    pub fn embed(&self, samples: &[f32]) -> Option<Vec<f32>> {
        if samples.is_empty() || self.dim() == 0 {
            return None;
        }

        unsafe {
            let stream = (self.sherpa.extractor_stream)(self.ptr);
            if stream.is_null() {
                return None;
            }
            (self.sherpa.online_accept)(
                stream,
                SAMPLE_RATE,
                samples.as_ptr(),
                samples.len() as i32,
            );
            (self.sherpa.online_finished)(stream);

            let ready = (self.sherpa.extractor_ready)(self.ptr, stream) != 0;
            if !ready {
                (self.sherpa.destroy_online_stream)(stream);
                return None;
            }

            let raw = (self.sherpa.extractor_compute)(self.ptr, stream);
            let embedding = if raw.is_null() {
                None
            } else {
                let values = std::slice::from_raw_parts(raw, self.dim()).to_vec();
                (self.sherpa.destroy_embedding)(raw);
                Some(values)
            };

            (self.sherpa.destroy_online_stream)(stream);
            embedding
        }
    }
}

impl Drop for SpeakerExtractor {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.sherpa.destroy_extractor)(self.ptr) };
            self.ptr = ptr::null();
        }
    }
}

fn cstring_path(path: &Path) -> Result<CString> {
    CString::new(path.to_string_lossy().as_bytes())
        .with_context(|| format!("path contains a NUL byte: {}", path.display()))
}

unsafe fn read_c_string_at(base: *const c_void, offset: usize) -> String {
    let slot = (base as *const u8).add(offset) as *const *const c_char;
    let value = ptr::read_unaligned(slot);
    if value.is_null() {
        String::new()
    } else {
        CStr::from_ptr(value).to_string_lossy().into_owned()
    }
}

fn prefer_dll_dir(dir: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW;
        let wide: Vec<u16> = dir
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let ok = unsafe { SetDllDirectoryW(wide.as_ptr()) };
        if ok == 0 {
            bail!("failed to prefer DLL directory {}", dir.display());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        Ok(())
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_sizes_match_c_api() {
        assert_eq!(std::mem::size_of::<RecognizerConfig>(), 608);
        assert_eq!(std::mem::size_of::<VadConfig>(), 88);
        assert_eq!(std::mem::size_of::<SpeakerConfig>(), 24);
        assert_eq!(std::mem::size_of::<OnlineRecognizerConfig>(), 272);
        assert_eq!(std::mem::size_of::<SpeechSegment>(), 24);
    }

    #[test]
    fn offsets_are_consistent() {
        assert_eq!(SENSE_VOICE_MODEL_OFFSET + 8, SENSE_VOICE_LANGUAGE_OFFSET);
        assert_eq!(SENSE_VOICE_LANGUAGE_OFFSET + 8, SENSE_VOICE_ITN_OFFSET);
        assert!(abi_offsets_ok());
    }

    #[test]
    fn vad_windows_keep_a_short_tail() {
        let mut pending = Vec::new();
        pending.extend_from_slice(&[1.0, 2.0, 3.0, 4.0, 5.0]);
        let mut windows = Vec::new();
        take_full_windows(&mut pending, 2, |window| windows.push(window.to_vec()));
        assert_eq!(windows, vec![vec![1.0, 2.0], vec![3.0, 4.0]]);
        assert_eq!(pending, vec![5.0]);
        pending.extend_from_slice(&[6.0, 7.0]);
        take_full_windows(&mut pending, 2, |window| windows.push(window.to_vec()));
        assert_eq!(windows[2], vec![5.0, 6.0]);
        assert_eq!(pending, vec![7.0]);
        assert!(pad_window(&mut pending, 2));
        assert_eq!(pending, vec![7.0, 0.0]);
    }

    #[test]
    fn handwritten_offsets_match_vendored_header() {
        let measured = measure_header_layout();
        let expected = [
            ("recognizer_size", RECOGNIZER_CONFIG_SIZE),
            ("feat_sample_rate", 0),
            ("feat_dim", 4),
            ("tokens", MODEL_TOKENS_OFFSET),
            ("num_threads", MODEL_NUM_THREADS_OFFSET),
            ("debug", MODEL_DEBUG_OFFSET),
            ("provider", MODEL_PROVIDER_OFFSET),
            ("sense_model", SENSE_VOICE_MODEL_OFFSET),
            ("sense_lang", SENSE_VOICE_LANGUAGE_OFFSET),
            ("sense_itn", SENSE_VOICE_ITN_OFFSET),
            ("decoding", DECODING_METHOD_OFFSET),
            ("vad_size", VAD_CONFIG_SIZE),
            ("vad_model", VAD_MODEL_OFFSET),
            ("vad_threshold", VAD_THRESHOLD_OFFSET),
            ("vad_min_silence", VAD_MIN_SILENCE_OFFSET),
            ("vad_min_speech", VAD_MIN_SPEECH_OFFSET),
            ("vad_window", VAD_WINDOW_SIZE_OFFSET),
            ("vad_max_speech", VAD_MAX_SPEECH_OFFSET),
            ("vad_sample_rate", VAD_SAMPLE_RATE_OFFSET),
            ("vad_threads", VAD_NUM_THREADS_OFFSET),
            ("vad_provider", VAD_PROVIDER_OFFSET),
            ("vad_debug", VAD_DEBUG_OFFSET),
            ("speaker_size", SPEAKER_CONFIG_SIZE),
            ("speaker_model", SPEAKER_MODEL_OFFSET),
            ("speaker_threads", SPEAKER_NUM_THREADS_OFFSET),
            ("speaker_debug", SPEAKER_DEBUG_OFFSET),
            ("speaker_provider", SPEAKER_PROVIDER_OFFSET),
            ("segment_size", SEGMENT_SIZE),
            ("segment_samples", SEGMENT_SAMPLES_OFFSET),
            ("segment_n", SEGMENT_N_OFFSET),
            ("result_size", RESULT_SIZE),
            ("result_text", RESULT_TEXT_OFFSET),
            ("result_lang", RESULT_LANG_OFFSET),
            ("online_config_size", ONLINE_CONFIG_SIZE),
            ("online_encoder", ONLINE_ENCODER_OFFSET),
            ("online_decoder", ONLINE_DECODER_OFFSET),
            ("online_joiner", ONLINE_JOINER_OFFSET),
            ("online_tokens", ONLINE_TOKENS_OFFSET),
            ("online_threads", ONLINE_NUM_THREADS_OFFSET),
            ("online_provider", ONLINE_PROVIDER_OFFSET),
            ("online_debug", ONLINE_DEBUG_OFFSET),
            ("online_decoding", ONLINE_DECODING_OFFSET),
            ("online_modeling_unit", ONLINE_MODELING_UNIT_OFFSET),
            ("online_bpe_vocab", ONLINE_BPE_VOCAB_OFFSET),
            ("online_max_active_paths", ONLINE_MAX_ACTIVE_PATHS_OFFSET),
            ("online_enable_endpoint", ONLINE_ENABLE_ENDPOINT_OFFSET),
            ("online_rule1", ONLINE_RULE1_OFFSET),
            ("online_rule2", ONLINE_RULE2_OFFSET),
            ("online_rule3", ONLINE_RULE3_OFFSET),
            ("online_hotwords_score", ONLINE_HOTWORDS_SCORE_OFFSET),
        ];
        for (name, value) in expected {
            let got = measured
                .get(name)
                .copied()
                .unwrap_or_else(|| panic!("header probe missing {name}"));
            assert_eq!(
                got, value,
                "{name} drifted from third_party/sherpa-onnx/c-api.h"
            );
        }
    }

    fn measure_header_layout() -> std::collections::HashMap<String, usize> {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let source = manifest.join("tests").join("sherpa_abi_layout.c");
        let include = manifest.join("third_party").join("sherpa-onnx");
        let output =
            std::env::temp_dir().join(format!("local-voice-abi-layout-{}.exe", std::process::id()));
        compile_header_probe(&source, &include, &output);
        let probe = std::process::Command::new(&output)
            .output()
            .expect("run ABI layout probe");
        let _ = std::fs::remove_file(&output);
        assert!(
            probe.status.success(),
            "ABI layout probe failed: {}",
            String::from_utf8_lossy(&probe.stderr)
        );
        String::from_utf8_lossy(&probe.stdout)
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let name = parts.next()?.to_string();
                let value = parts.next()?.parse().ok()?;
                Some((name, value))
            })
            .collect()
    }

    fn compile_header_probe(source: &Path, include: &Path, output: &Path) {
        if compile_with("clang", source, include, output)
            || compile_with("gcc", source, include, output)
            || compile_with_msvc(source, include, output)
        {
            return;
        }
        panic!("need clang, gcc, or MSVC cl to verify sherpa ABI against c-api.h");
    }

    fn compile_with(compiler: &str, source: &Path, include: &Path, output: &Path) -> bool {
        std::process::Command::new(compiler)
            .arg(format!("-I{}", include.display()))
            .arg("-o")
            .arg(output)
            .arg(source)
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    fn compile_with_msvc(source: &Path, include: &Path, output: &Path) -> bool {
        if std::process::Command::new("cl")
            .arg("/nologo")
            .arg(format!("/I{}", include.display()))
            .arg(format!("/Fe:{}", output.display()))
            .arg(source)
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
        {
            return true;
        }

        let vswhere =
            PathBuf::from(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
        if !vswhere.is_file() {
            return false;
        }
        let Ok(found) = std::process::Command::new(&vswhere)
            .args([
                "-latest",
                "-products",
                "*",
                "-requires",
                "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                "-property",
                "installationPath",
            ])
            .output()
        else {
            return false;
        };
        let install = String::from_utf8_lossy(&found.stdout).trim().to_string();
        if install.is_empty() {
            return false;
        }
        let vcvars = PathBuf::from(install)
            .join("VC")
            .join("Auxiliary")
            .join("Build")
            .join("vcvars64.bat");
        if !vcvars.is_file() {
            return false;
        }
        let command = format!(
            "call \"{}\" && cl /nologo /I\"{}\" /Fe:\"{}\" \"{}\"",
            vcvars.display(),
            include.display(),
            output.display(),
            source.display()
        );
        std::process::Command::new("cmd")
            .args(["/C", &command])
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    #[test]
    fn loads_shared_runtime_when_libs_are_present() {
        let Ok(dir) = resolve_lib_dir(None) else {
            return;
        };
        let sherpa = Sherpa::shared(&dir).expect("sherpa runtime");
        let version = sherpa.version();
        assert!(
            version.starts_with("1.13."),
            "unexpected sherpa version {version}"
        );
    }

    #[test]
    fn xasr_streams_sample_when_models_are_installed() {
        let Ok(dir) = resolve_lib_dir(None) else {
            return;
        };
        let Ok(store) = crate::models::Store::resolve(None) else {
            return;
        };
        if !store.ready_for_streaming() {
            return;
        }
        let sample = store.home().join("sample.wav");
        if !sample.is_file() {
            return;
        }
        let sherpa = Sherpa::shared(&dir).expect("sherpa runtime");
        let recognizer = OnlineRecognizer::new(
            &sherpa,
            &store.require(crate::models::Role::StreamEncoder).unwrap(),
            &store.require(crate::models::Role::StreamDecoder).unwrap(),
            &store.require(crate::models::Role::StreamJoiner).unwrap(),
            &store.require(crate::models::Role::StreamTokens).unwrap(),
            2,
        )
        .expect("x-asr recognizer");
        let stream = recognizer.create_stream().expect("x-asr stream");
        let clip = crate::audio::read_wav(&sample).expect("sample wav");
        let samples = crate::audio::to_target_rate(clip);
        let mut partials = 0usize;
        let mut last = String::new();
        for chunk in samples.chunks(3_200) {
            stream.accept(chunk, SAMPLE_RATE);
            stream.decode_ready();
            let text = stream.text();
            if !text.is_empty() && text != last {
                partials += 1;
                last = text;
            }
        }
        let tail = vec![0.0f32; 8_000];
        stream.accept(&tail, SAMPLE_RATE);
        stream.finish();
        let final_text = stream.text();
        assert!(partials >= 2, "expected incremental drafts, got {partials}");
        assert!(
            final_text.contains("今天天气不错"),
            "unexpected X-ASR text: {final_text}"
        );
    }

    #[test]
    fn xasr_hotword_stream_decodes_sample_when_bpe_is_installed() {
        let Ok(dir) = resolve_lib_dir(None) else {
            return;
        };
        let Ok(store) = crate::models::Store::resolve(None) else {
            return;
        };
        if !store.ready_for_hotwords() {
            return;
        }
        let sample = store.home().join("sample.wav");
        if !sample.is_file() {
            return;
        }
        let vocab = store
            .ensure_bpe_vocab()
            .expect("bpe vocab")
            .expect("bpe vocab path");
        let sherpa = Sherpa::shared(&dir).expect("sherpa runtime");
        let recognizer = OnlineRecognizer::with_hotwords(
            &sherpa,
            &store.require(crate::models::Role::StreamEncoder).unwrap(),
            &store.require(crate::models::Role::StreamDecoder).unwrap(),
            &store.require(crate::models::Role::StreamJoiner).unwrap(),
            &store.require(crate::models::Role::StreamTokens).unwrap(),
            2,
            Some(&vocab),
            1.5,
        )
        .expect("x-asr hotword recognizer");
        let stream = recognizer
            .create_stream_with_hotwords(&crate::letters::hotwords(&[]))
            .expect("x-asr hotword stream");
        let clip = crate::audio::read_wav(&sample).expect("sample wav");
        let samples = crate::audio::to_target_rate(clip);
        for chunk in samples.chunks(3_200) {
            stream.accept(chunk, SAMPLE_RATE);
            stream.decode_ready();
        }
        let tail = vec![0.0f32; 8_000];
        stream.accept(&tail, SAMPLE_RATE);
        stream.finish();
        let final_text = stream.text();
        assert!(
            final_text.contains("今天天气不错"),
            "unexpected hotword X-ASR text: {final_text}"
        );
    }
}
