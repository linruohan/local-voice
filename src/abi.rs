use std::ffi::{c_char, c_float, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;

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

const RESULT_TEXT_OFFSET: usize = 0;
const RESULT_LANG_OFFSET: usize = 48;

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

        let mut paths = std::env::var_os("PATH").unwrap_or_default();
        let mut entries = vec![dir.to_path_buf()];
        entries.extend(std::env::split_paths(&paths));
        paths = std::env::join_paths(entries).context("failed to extend PATH for DLL lookup")?;
        std::env::set_var("PATH", paths);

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
                version,
            })
        }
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

        Ok(Self {
            sherpa: Arc::clone(sherpa),
            ptr,
        })
    }

    pub fn accept(&self, samples: &[f32]) {
        for window in samples.chunks(512) {
            unsafe { (self.sherpa.vad_accept)(self.ptr, window.as_ptr(), window.len() as i32) };
        }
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
        unsafe { (self.sherpa.vad_flush)(self.ptr) };
    }

    pub fn reset(&self) {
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
    ]
}

pub fn abi_offsets_ok() -> bool {
    let rec = std::mem::size_of::<RecognizerConfig>() == RECOGNIZER_CONFIG_SIZE;
    let vad = std::mem::size_of::<VadConfig>() == VAD_CONFIG_SIZE;
    let speaker = std::mem::size_of::<SpeakerConfig>() == SPEAKER_CONFIG_SIZE;
    let segment = std::mem::size_of::<SpeechSegment>() == 24
        && std::mem::offset_of!(SpeechSegment, samples) == 8
        && std::mem::offset_of!(SpeechSegment, n) == 16;
    rec && vad && speaker && segment
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_sizes_match_c_api() {
        assert_eq!(std::mem::size_of::<RecognizerConfig>(), 608);
        assert_eq!(std::mem::size_of::<VadConfig>(), 88);
        assert_eq!(std::mem::size_of::<SpeakerConfig>(), 24);
        assert_eq!(std::mem::size_of::<SpeechSegment>(), 24);
    }

    #[test]
    fn offsets_are_consistent() {
        assert_eq!(SENSE_VOICE_MODEL_OFFSET + 8, SENSE_VOICE_LANGUAGE_OFFSET);
        assert_eq!(SENSE_VOICE_LANGUAGE_OFFSET + 8, SENSE_VOICE_ITN_OFFSET);
        assert!(abi_offsets_ok());
    }
}
