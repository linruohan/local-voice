use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

use crate::abi::{OnlineRecognizer, OnlineStream, Vad};
use crate::audio::{StreamResampler, TARGET_RATE};
use crate::capture::MicInput;
use crate::dictionary::Dictionary;
use crate::gate::{self, GateThresholds, Voiceprint};
use crate::long::LongState;
use crate::models::Store;
use crate::pause::Pause;
use crate::pipeline::{
    default_threads, Engine, EngineOptions, RecognitionParts, SHORT_UTTERANCE_SECONDS,
    VAD_BUFFER_SECONDS,
};
use crate::rewrite::{self, PolishOptions};

const PARTIAL_INTERVAL: Duration = Duration::from_millis(1_200);
const PARTIAL_MIN_SECONDS: f32 = 0.8;
const PARTIAL_GROW_SECONDS: f32 = 0.35;
const IDLE_TIMEOUT: Duration = Duration::from_millis(50);
const PARTIAL_WINDOW_SECONDS: f32 = 12.0;
/// Draft decoding only needs the latest stretch of speech. The 12 s buffer
/// stays for the short-utterance fallback; the preview itself stays cheap.
const PREVIEW_DECODE_SECONDS: f32 = 6.0;
/// Keep listening for trailing microphone data after the key is released so
/// fast releases do not swallow the last syllable. The tail ends as soon as
/// the audio goes quiet (with a hard cap), so releasing after speech does
/// not add a fixed delay before the final text appears.
const TAIL_STEP: Duration = Duration::from_millis(60);
const TAIL_QUIET_MS: u32 = 300;
const SHORT_HOLD: Duration = Duration::from_millis(1_500);
const SHORT_TAIL_LIMIT: Duration = Duration::from_millis(800);
const LONG_TAIL_LIMIT: Duration = Duration::from_millis(160);
/// Zipformer needs right-context after the last syllable. Feed decoder silence
/// instead of waiting on the wall clock.
const DECODER_SILENCE_SECONDS: f32 = 2.4;
const DECODER_SILENCE_ENDPOINT_SECONDS: f32 = 1.2;
const DECODER_SILENCE_CONSERVATIVE_SECONDS: f32 = 3.0;
const STARTUP_SAMPLES: usize = TARGET_RATE as usize * 1600 / 1000;
const STARTUP_CHUNK: usize = TARGET_RATE as usize * 30 / 1000;
const STREAM_CHUNK: usize = TARGET_RATE as usize * 40 / 1000;
/// VAD segments closer than this still belong to the same speech run, so the
/// relaxed `continue_threshold` applies to their voiceprint gate.
const CONTINUE_GAP_SAMPLES: usize = TARGET_RATE as usize / 2;

pub type SharedDictionary = Arc<RwLock<Dictionary>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Ready,
    Status(String),
    Partial(String),
    Final(String),
    Error(String),
    Stopped,
    /// sherpa-onnx runtime version, reported once after the engine loads so
    /// the UI never needs to load the DLL just to show it.
    Version(String),
}

#[derive(Debug)]
pub enum Command {
    Start,
    Stop(u64),
    Cancel(u64),
    Unload,
    Enroll {
        clips: Vec<Vec<f32>>,
        reply: Sender<std::result::Result<Voiceprint, String>>,
    },
    Exit,
}

#[derive(Clone)]
pub struct SessionConfig {
    pub home: PathBuf,
    pub lib_dir: Option<PathBuf>,
    pub device: Option<String>,
    pub language: Option<String>,
    pub threads: i32,
    pub voiceprint: Option<PathBuf>,
    pub strictness: GateThresholds,
    pub dictionary: SharedDictionary,
    pub models_dir: PathBuf,
    pub use_vad: bool,
    pub live_preview: bool,
    pub polish: PolishOptions,
    /// Toggle-mode auto stop after this much trailing silence. 0 disables.
    pub auto_stop_silence_ms: u32,
    /// Terms picked from the focused field for this utterance.
    pub context_terms: Arc<RwLock<Vec<String>>>,
    /// Streaming hotword boost.
    pub hotword_score: f32,
    /// Milliseconds of warm-microphone audio kept before the key press.
    pub preroll_ms: u32,
    pub short_hold_ms: u32,
    pub tail_grace_ms: u32,
    /// When true, dictation loads X-ASR only. When false, it loads SenseVoice only.
    pub streaming: bool,
    /// Split internally on pauses, keep the original PCM, and wait for a manual end.
    pub long_dictation: bool,
    /// Format the current draft during a mid-utterance pause.
    pub pause_precompute: bool,
    /// Use a longer decoder silence after release.
    pub conservative_tail: bool,
}

impl SessionConfig {
    pub fn new(home: PathBuf) -> Self {
        let models_dir = home.join("models");
        Self {
            home,
            lib_dir: None,
            device: None,
            language: None,
            threads: default_threads(),
            voiceprint: None,
            strictness: GateThresholds {
                threshold: 0.5,
                continue_threshold: 0.4,
            },
            dictionary: Arc::new(RwLock::new(Dictionary::default())),
            models_dir,
            use_vad: true,
            live_preview: true,
            polish: PolishOptions::default(),
            auto_stop_silence_ms: 0,
            context_terms: Arc::new(RwLock::new(Vec::new())),
            hotword_score: 1.5,
            preroll_ms: 400,
            short_hold_ms: 1_500,
            tail_grace_ms: 800,
            streaming: true,
            long_dictation: false,
            pause_precompute: false,
            conservative_tail: false,
        }
    }

    pub fn apply_settings(&mut self, settings: &crate::config::Settings) {
        self.polish = PolishOptions::load(&self.home, settings);
        self.hotword_score = settings.hotword_score();
        self.preroll_ms = settings.preroll_ms;
        self.short_hold_ms = settings.short_hold_ms;
        self.tail_grace_ms = settings.tail_grace_ms;
        self.streaming = settings.streaming();
        self.long_dictation = settings.long_dictation;
        self.pause_precompute = settings.pause_precompute;
        self.conservative_tail = settings.conservative_tail;
        self.auto_stop_silence_ms = if settings.long_dictation {
            0
        } else if settings.trigger_mode == "toggle" {
            settings.toggle_silence_ms
        } else {
            0
        };
    }
}

/// Events are emitted from the worker and the recognition thread; the shared
/// boxed closure keeps the `Session::start` signature simple.
type SharedEmit = Arc<Mutex<Box<dyn Fn(Event) + Send>>>;

fn emit_event(emit: &SharedEmit, event: Event) {
    if let Ok(guard) = emit.lock() {
        guard(event);
    }
}

fn read_dictionary(dictionary: &SharedDictionary) -> std::sync::RwLockReadGuard<'_, Dictionary> {
    dictionary
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn polish_text(
    dictionary: &SharedDictionary,
    options: &PolishOptions,
    raw: &str,
    final_text: bool,
) -> String {
    let dictionary = read_dictionary(dictionary);
    if final_text {
        rewrite::polish(raw, &dictionary, options)
    } else {
        rewrite::polish_preview(raw, &dictionary, options)
    }
}

fn session_hotwords(
    dictionary: &SharedDictionary,
    context: &SharedContext,
    extra: &[String],
    letter_hotwords: bool,
) -> Vec<String> {
    let mut words = context
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    words.truncate(8);
    let mut offered = extra.to_vec();
    offered.extend(read_dictionary(dictionary).hotword_terms());
    let offered = if letter_hotwords {
        crate::letters::hotwords(&offered)
    } else {
        offered
            .into_iter()
            .filter(|word| word.chars().count() > 1)
            .collect()
    };
    for word in offered {
        if words.len() >= 24 {
            break;
        }
        if !words.iter().any(|existing| existing == &word) {
            words.push(word);
        }
    }
    words
}

type SharedContext = Arc<RwLock<Vec<String>>>;
type SharedPolish = Arc<RwLock<PolishOptions>>;

fn read_polish(polish: &SharedPolish) -> PolishOptions {
    polish
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn open_stream(
    recognizer: &OnlineRecognizer,
    dictionary: &SharedDictionary,
    context: &SharedContext,
    extra: &[String],
    letter_hotwords: bool,
) -> Result<OnlineStream> {
    recognizer.create_stream_with_hotwords(&session_hotwords(
        dictionary,
        context,
        extra,
        letter_hotwords,
    ))
}

/// Re-chunk streaming audio so the first 1.6 s is fed in 30 ms blocks.
struct StreamChunker {
    pending: Vec<f32>,
    startup_remaining: usize,
}

impl StreamChunker {
    fn new() -> Self {
        Self {
            pending: Vec::new(),
            startup_remaining: STARTUP_SAMPLES,
        }
    }

    fn realign(&mut self) {
        self.startup_remaining = STARTUP_SAMPLES;
    }

    fn push(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        self.pending.extend_from_slice(samples);
        let mut blocks = Vec::new();
        while let Some(block) = self.take_full() {
            blocks.push(block);
        }
        blocks
    }

    fn take_full(&mut self) -> Option<Vec<f32>> {
        let size = match self.startup_remaining {
            STARTUP_SAMPLES => STARTUP_CHUNK,
            0 => STREAM_CHUNK,
            remaining => remaining.min(STREAM_CHUNK),
        };
        if self.pending.len() < size {
            return None;
        }
        self.startup_remaining = self.startup_remaining.saturating_sub(size);
        Some(self.pending.drain(..size).collect())
    }

    fn flush(&mut self) -> Option<Vec<f32>> {
        if self.pending.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.pending))
        }
    }
}

fn send_stream_audio(tx: &Sender<PreviewMsg>, chunker: &mut StreamChunker, samples: &[f32]) {
    for block in chunker.push(samples) {
        let _ = tx.send(PreviewMsg::Audio(block));
    }
}

/// Preview drafts wait until speech energy shows up in 2 of the last 3
/// 40 ms windows. Audio still feeds the stream so the final is complete.
#[derive(Debug, Default)]
struct RmsGate {
    recent: [bool; 3],
    filled: usize,
}

impl RmsGate {
    const CHUNK: usize = (TARGET_RATE as usize * 40) / 1000;
    const THRESHOLD: f32 = 0.02;

    fn reset(&mut self) {
        *self = Self::default();
    }

    fn observe(&mut self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        for chunk in samples.chunks(Self::CHUNK.max(1)) {
            let energy = chunk.iter().map(|value| value * value).sum::<f32>() / chunk.len() as f32;
            let loud = energy.sqrt() >= Self::THRESHOLD;
            if self.filled < 3 {
                self.recent[self.filled] = loud;
                self.filled += 1;
            } else {
                self.recent[0] = self.recent[1];
                self.recent[1] = self.recent[2];
                self.recent[2] = loud;
            }
        }
    }

    fn allows_preview(&self) -> bool {
        self.recent.iter().filter(|loud| **loud).count() >= 2
    }
}

fn drain_stream_audio(partial_rx: &Receiver<PreviewMsg>, stream: &OnlineStream) {
    loop {
        match partial_rx.try_recv() {
            Ok(PreviewMsg::Audio(chunk)) => {
                if !chunk.is_empty() {
                    stream.accept(&chunk, TARGET_RATE as i32);
                }
            }
            // Leave the actual reset to the segment/finish handler so a queued
            // Reset cannot wipe the stream before the final text is read.
            Ok(PreviewMsg::Reset) => {}
            Ok(PreviewMsg::Snapshot(_)) => {}
            Err(_) => break,
        }
    }
    stream.decode_ready();
}

fn decode_stream_raw(
    stream: &OnlineStream,
    partial_rx: &Receiver<PreviewMsg>,
    conservative_tail: bool,
) -> String {
    drain_stream_audio(partial_rx, stream);
    let seconds = if conservative_tail {
        DECODER_SILENCE_CONSERVATIVE_SECONDS
    } else if stream.is_endpoint() {
        DECODER_SILENCE_ENDPOINT_SECONDS
    } else {
        DECODER_SILENCE_SECONDS
    };
    let silence = vec![0.0f32; (seconds * TARGET_RATE as f32) as usize];
    stream.accept(&silence, TARGET_RATE as i32);
    stream.decode_ready();
    stream.text().trim().to_string()
}

fn finalize_stream_text(
    stream: &OnlineStream,
    partial_rx: &Receiver<PreviewMsg>,
    dictionary: &SharedDictionary,
    polish: &PolishOptions,
    decode: &mut StreamDecode,
) -> String {
    let tail = decode_stream_raw(stream, partial_rx, decode.conservative_tail);
    let raw = decode.long.finish_raw(&tail);
    if raw == tail {
        if let Some(text) = decode.pause.take(&tail) {
            return text;
        }
    }
    finish_text(dictionary, polish, &raw)
}

struct StreamDecode {
    last_text: String,
    last_raw: String,
    rms: RmsGate,
    pause: Pause,
    pause_precompute: bool,
    conservative_tail: bool,
    long: LongState,
}

impl StreamDecode {
    fn new(long_dictation: bool, pause_precompute: bool, conservative_tail: bool) -> Self {
        Self {
            last_text: String::new(),
            last_raw: String::new(),
            rms: RmsGate::default(),
            pause: Pause::default(),
            pause_precompute,
            conservative_tail,
            long: LongState::new(long_dictation),
        }
    }

    fn reset_utterance(&mut self) {
        self.last_text.clear();
        self.last_raw.clear();
        self.rms.reset();
        self.pause.reset();
        self.long.reset();
    }
}

fn finish_text(dictionary: &SharedDictionary, options: &PolishOptions, raw: &str) -> String {
    let repaired = {
        let dictionary = read_dictionary(dictionary);
        rewrite::speech_repair_changed(raw, &dictionary, options)
    };
    LAST_FINAL_REPAIRED.store(repaired, Ordering::Relaxed);
    rewrite::finish_sentence(
        &polish_text(dictionary, options, raw, true),
        options.final_punctuation,
    )
}

static LAST_FINAL_REPAIRED: AtomicBool = AtomicBool::new(false);

/// True when the latest finished sentence was rewritten by speech repair.
pub fn take_last_final_repaired() -> bool {
    LAST_FINAL_REPAIRED.swap(false, Ordering::Relaxed)
}

pub struct Session {
    commands: Sender<Command>,
    recording: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    press_id: Arc<AtomicU64>,
    dictionary: SharedDictionary,
    context_terms: SharedContext,
    polish: SharedPolish,
    handle: Option<JoinHandle<()>>,
}

impl Session {
    pub fn start<F>(config: SessionConfig, auto_start: bool, emit: F) -> Session
    where
        F: Fn(Event) + Send + 'static,
    {
        let (commands, receiver) = mpsc::channel::<Command>();
        let recording = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&recording);
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_flag = Arc::clone(&cancelled);
        let press_id = Arc::new(AtomicU64::new(0));
        let press_flag = Arc::clone(&press_id);
        let dictionary = Arc::clone(&config.dictionary);
        let context_terms = Arc::clone(&config.context_terms);
        let polish = Arc::new(RwLock::new(config.polish.clone()));
        let polish_thread = Arc::clone(&polish);
        let shared: SharedEmit = Arc::new(Mutex::new(Box::new(emit)));
        let shared_thread = Arc::clone(&shared);
        let handle = std::thread::spawn(move || {
            worker(
                config,
                receiver,
                flag,
                cancel_flag,
                press_flag,
                polish_thread,
                shared_thread,
            );
        });
        let session = Self {
            commands,
            recording,
            cancelled,
            press_id,
            dictionary,
            context_terms,
            polish,
            handle: Some(handle),
        };
        if auto_start {
            session.press();
        }
        session
    }

    /// Swap in an updated dictionary without reloading the models; the next
    /// partial, segment and fallback pass all use it immediately.
    pub fn set_dictionary(&self, dictionary: Dictionary) {
        let mut guard = self
            .dictionary
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = dictionary;
    }

    /// Swap polish options without reloading the models.
    pub fn set_polish(&self, polish: PolishOptions) {
        let mut guard = self
            .polish
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = polish;
    }

    pub fn set_context_terms(&self, terms: Vec<String>) {
        let mut guard = self
            .context_terms
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = terms;
    }

    pub fn press(&self) {
        // Arm immediately so a late Stopped from the previous turn cannot look
        // like this new capture has already finished.
        self.press_id.fetch_add(1, Ordering::Relaxed);
        self.cancelled.store(false, Ordering::Relaxed);
        self.recording.store(true, Ordering::Relaxed);
        let _ = self.commands.send(Command::Start);
    }

    pub fn release(&self) {
        let stopped_id = self.press_id.load(Ordering::Relaxed);
        self.recording.store(false, Ordering::Relaxed);
        let _ = self.commands.send(Command::Stop(stopped_id));
    }

    /// Stop the current utterance without emitting a final transcript.
    pub fn cancel(&self) {
        let stopped_id = self.press_id.load(Ordering::Relaxed);
        self.cancelled.store(true, Ordering::Relaxed);
        self.recording.store(false, Ordering::Relaxed);
        let _ = self.commands.send(Command::Cancel(stopped_id));
    }

    /// Drop the resident models while keeping the session thread alive, so the
    /// next press can reload without rebuilding the worker.
    pub fn unload(&self) {
        self.recording.store(false, Ordering::Relaxed);
        let _ = self.commands.send(Command::Unload);
    }

    /// Build a voiceprint on the session worker so enrollment can reuse the
    /// already loaded VAD and speaker models.
    pub fn build_voiceprint(&self, clips: Vec<Vec<f32>>) -> Result<Voiceprint> {
        let (reply, answer) = mpsc::channel();
        self.commands
            .send(Command::Enroll { clips, reply })
            .map_err(|_| anyhow::anyhow!("识别会话已退出"))?;
        match answer.recv_timeout(Duration::from_secs(60)) {
            Ok(Ok(print)) => Ok(print),
            Ok(Err(error)) => bail!("{error}"),
            Err(_) => bail!("生成声纹超时"),
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recording.load(Ordering::Relaxed)
    }

    pub fn is_finished(&self) -> bool {
        self.handle
            .as_ref()
            .map(|handle| handle.is_finished())
            .unwrap_or(true)
    }

    pub fn shutdown(&mut self) {
        self.stop_worker();
    }

    fn stop_worker(&mut self) {
        // capture() waits on this flag. Clearing it first lets the worker
        // leave the microphone loop and observe Exit, so join cannot hang
        // if the session is dropped while the key is still held.
        self.recording.store(false, Ordering::Relaxed);
        let _ = self.commands.send(Command::Exit);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

/// Requests from the audio thread to the recognition thread. Inference never
/// runs on the audio thread, so microphone data keeps flowing while the
/// recognizer works. Partial previews travel on their own channel; the
/// recognition thread drains it and keeps only the newest snapshot.
enum RecogMsg {
    /// One VAD segment plus the voiceprint threshold to apply (first segments
    /// of a speech run use the strict value, close-following ones the relaxed
    /// continue threshold).
    Segment { samples: Vec<f32>, threshold: f32 },
    /// Capture ended: flush remaining work, optionally recognize the whole
    /// session buffer as a fallback, then acknowledge.
    Finish {
        fallback: Option<Vec<f32>>,
        gate_threshold: f32,
        done: Sender<()>,
    },
    /// Drop the current utterance and reopen the stream without a final.
    Discard { done: Sender<()> },
    Enroll {
        clips: Vec<Vec<f32>>,
        reply: Sender<std::result::Result<Voiceprint, String>>,
    },
}

enum PreviewMsg {
    Snapshot(Vec<f32>),
    Audio(Vec<f32>),
    Reset,
}

struct LoadedEngine {
    vad: Vad,
    seg_tx: Sender<RecogMsg>,
    partial_tx: Sender<PreviewMsg>,
    recog: Option<JoinHandle<()>>,
    has_speaker: bool,
    streaming: bool,
}

impl LoadedEngine {
    fn shutdown(mut self) {
        drop(self.seg_tx);
        drop(self.partial_tx);
        if let Some(handle) = self.recog.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_engine(
    config: &SessionConfig,
    polish: SharedPolish,
    emit: &SharedEmit,
    need_speaker: bool,
) -> Result<LoadedEngine> {
    emit_event(emit, Event::Status("正在加载模型…".to_string()));
    let streaming = if config.streaming {
        match load_streaming(config, emit) {
            Some(recognizer) => Some(recognizer),
            None => bail!("流式模式需要 X-ASR 模型，请先下载或改用非流式"),
        }
    } else {
        None
    };
    let streaming_on = streaming.is_some();
    let (parts, vad, voiceprint, version) = load_engine(config, need_speaker, !config.streaming)?;
    let (seg_tx, seg_rx) = mpsc::channel::<RecogMsg>();
    let (partial_tx, partial_rx) = mpsc::channel::<PreviewMsg>();
    let dictionary = Arc::clone(&config.dictionary);
    let context_terms = Arc::clone(&config.context_terms);
    let live_preview = config.live_preview;
    let long_dictation = config.long_dictation;
    let pause_precompute = config.pause_precompute;
    let conservative_tail = config.conservative_tail;
    let emit_thread = Arc::clone(emit);
    let recog = std::thread::Builder::new()
        .name("local-voice-recognize".to_string())
        .spawn(move || {
            recognition_worker(
                parts,
                streaming,
                dictionary,
                context_terms,
                polish,
                live_preview,
                long_dictation,
                pause_precompute,
                conservative_tail,
                voiceprint,
                emit_thread,
                seg_rx,
                partial_rx,
            );
        })
        .context("无法启动识别线程")?;
    emit_event(emit, Event::Ready);
    if let Some(version) = version {
        emit_event(emit, Event::Version(version));
    }
    Ok(LoadedEngine {
        vad,
        seg_tx,
        partial_tx,
        recog: Some(recog),
        has_speaker: need_speaker,
        streaming: streaming_on,
    })
}

fn load_streaming(config: &SessionConfig, emit: &SharedEmit) -> Option<OnlineRecognizer> {
    let store = Store::with_models_dir(config.home.clone(), config.models_dir.clone());
    if !store.ready_for_streaming() {
        return None;
    }
    let loaded = (|| -> Result<OnlineRecognizer> {
        let lib_dir = crate::abi::resolve_lib_dir(config.lib_dir.as_deref())?;
        let sherpa = crate::abi::Sherpa::shared(&lib_dir)?;
        let vocab = store.ensure_bpe_vocab().ok().flatten();
        let encoder = store.require(crate::models::Role::StreamEncoder)?;
        let decoder = store.require(crate::models::Role::StreamDecoder)?;
        let joiner = store.require(crate::models::Role::StreamJoiner)?;
        let tokens = store.require(crate::models::Role::StreamTokens)?;
        let threads = config.threads.max(1);
        match OnlineRecognizer::with_hotwords(
            &sherpa,
            &encoder,
            &decoder,
            &joiner,
            &tokens,
            threads,
            vocab.as_deref(),
            config.hotword_score,
        ) {
            Ok(recognizer) => Ok(recognizer),
            Err(error) if vocab.is_some() => {
                emit_event(
                    emit,
                    Event::Status(format!("热词解码不可用，改用普通流式识别：{error:#}")),
                );
                OnlineRecognizer::new(&sherpa, &encoder, &decoder, &joiner, &tokens, threads)
            }
            Err(error) => Err(error),
        }
    })();
    match loaded {
        Ok(recognizer) => Some(recognizer),
        Err(error) => {
            emit_event(
                emit,
                Event::Status(format!("X-ASR 流式模型加载失败：{error:#}")),
            );
            None
        }
    }
}

fn worker(
    config: SessionConfig,
    commands: Receiver<Command>,
    recording: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    press_id: Arc<AtomicU64>,
    polish: SharedPolish,
    emit: SharedEmit,
) {
    let mut loaded: Option<LoadedEngine> = None;
    let mut mic: Option<MicInput> = None;
    let mut preroll: Vec<f32> = Vec::new();

    loop {
        let warm = config.preroll_ms > 0 && loaded.is_some();
        if warm {
            if mic.as_ref().is_some_and(MicInput::has_error) {
                mic = None;
                preroll.clear();
            }
            if mic.is_none() {
                if let Ok(opened) = MicInput::open(config.device.as_deref()) {
                    mic = Some(opened);
                }
            }
            if let Some(input) = mic.as_ref() {
                refresh_preroll(input, &mut preroll, config.preroll_ms);
            }
        } else {
            mic = None;
            preroll.clear();
        }

        let command = if warm && mic.is_some() {
            match commands.recv_timeout(Duration::from_millis(20)) {
                Ok(command) => command,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match commands.recv() {
                Ok(command) => command,
                Err(_) => break,
            }
        };
        match command {
            Command::Start => {
                let mut exit_worker = false;
                // Keep the stream open across a quick repress so the next
                // utterance does not lose its first syllable to WASAPI reopen.
                if let Some(input) = mic.as_ref() {
                    if !preroll.is_empty() {
                        input.unread(&mut preroll);
                    }
                }
                while recording.load(Ordering::Relaxed) {
                    let started_id = press_id.load(Ordering::Relaxed);
                    if mic.as_ref().is_some_and(MicInput::has_error) {
                        mic = None;
                    }
                    if mic.is_none() {
                        // Open the microphone before the models finish loading so the
                        // first words after an idle unload are not lost.
                        match MicInput::open(config.device.as_deref()) {
                            Ok(opened) => {
                                emit_event(
                                    &emit,
                                    Event::Status(format!(
                                        "正在监听：{}（{} Hz）",
                                        opened.label, opened.sample_rate
                                    )),
                                );
                                mic = Some(opened);
                            }
                            Err(error) => {
                                if press_id.load(Ordering::Relaxed) == started_id {
                                    recording.store(false, Ordering::Relaxed);
                                }
                                emit_event(&emit, Event::Error(format!("{error:#}")));
                                emit_event(&emit, Event::Stopped);
                                break;
                            }
                        }
                    }
                    if loaded.is_none() {
                        match spawn_engine(
                            &config,
                            Arc::clone(&polish),
                            &emit,
                            config.voiceprint.is_some(),
                        ) {
                            Ok(engine) => loaded = Some(engine),
                            Err(error) => {
                                mic = None;
                                if press_id.load(Ordering::Relaxed) == started_id {
                                    recording.store(false, Ordering::Relaxed);
                                }
                                emit_event(&emit, Event::Error(format!("{error:#}")));
                                emit_event(&emit, Event::Stopped);
                                break;
                            }
                        }
                    }
                    let engine = loaded.as_ref().expect("engine loaded");
                    let input = mic.as_ref().expect("microphone open");
                    let result = capture(CaptureArgs {
                        mic: input,
                        vad: &engine.vad,
                        seg_tx: &engine.seg_tx,
                        partial_tx: &engine.partial_tx,
                        recording: &recording,
                        cancelled: &cancelled,
                        press_id: &press_id,
                        started_id,
                        commands: &commands,
                        emit: &emit,
                        strictness: config.strictness,
                        use_vad: config.use_vad,
                        live_preview: config.live_preview,
                        streaming: engine.streaming,
                        speech_repair: read_polish(&polish).speech_repair,
                        auto_stop_silence_ms: config.auto_stop_silence_ms,
                        short_hold_ms: config.short_hold_ms,
                        tail_grace_ms: config.tail_grace_ms,
                        long_dictation: config.long_dictation,
                    });
                    if press_id.load(Ordering::Relaxed) == started_id {
                        recording.store(false, Ordering::Relaxed);
                    }
                    let followup = match result {
                        Ok(followup) => followup,
                        Err(error) => {
                            emit_event(&emit, Event::Error(format!("{error:#}")));
                            CaptureFollowup::Continue
                        }
                    };
                    if !recording.load(Ordering::Relaxed)
                        || followup != CaptureFollowup::Continue
                        || mic.as_ref().is_some_and(MicInput::has_error)
                    {
                        mic = None;
                    }
                    emit_event(&emit, Event::Stopped);
                    match followup {
                        CaptureFollowup::Continue => {
                            // A newer press may already have armed recording.
                            // Loop again instead of waiting for a Start that
                            // this capture might already have consumed.
                        }
                        CaptureFollowup::Unload => {
                            if let Some(engine) = loaded.take() {
                                engine.shutdown();
                                emit_event(&emit, Event::Status("模型已卸载".to_string()));
                            }
                            break;
                        }
                        CaptureFollowup::Exit => {
                            exit_worker = true;
                            break;
                        }
                    }
                }
                if config.preroll_ms == 0 || loaded.is_none() || exit_worker {
                    mic = None;
                    preroll.clear();
                }
                if exit_worker {
                    break;
                }
            }
            Command::Stop(stopped_id) => {
                if press_id.load(Ordering::Relaxed) == stopped_id {
                    recording.store(false, Ordering::Relaxed);
                }
            }
            Command::Cancel(stopped_id) => {
                if press_id.load(Ordering::Relaxed) == stopped_id {
                    cancelled.store(true, Ordering::Relaxed);
                    recording.store(false, Ordering::Relaxed);
                }
            }
            Command::Unload => {
                recording.store(false, Ordering::Relaxed);
                mic = None;
                preroll.clear();
                if let Some(engine) = loaded.take() {
                    engine.shutdown();
                    emit_event(&emit, Event::Status("模型已卸载".to_string()));
                }
            }
            Command::Enroll { clips, reply } => {
                if recording.load(Ordering::Relaxed) {
                    let _ = reply.send(Err("请先结束当前听写再生成声纹".to_string()));
                    continue;
                }
                mic = None;
                preroll.clear();
                let needs_reload = loaded
                    .as_ref()
                    .map(|engine| !engine.has_speaker)
                    .unwrap_or(true);
                if needs_reload {
                    if let Some(engine) = loaded.take() {
                        engine.shutdown();
                    }
                    // Enrollment builds a new print; it must not fail just
                    // because the previous voiceprint file is missing.
                    let mut enroll_config = config.clone();
                    enroll_config.voiceprint = None;
                    enroll_config.live_preview = false;
                    match spawn_engine(&enroll_config, Arc::clone(&polish), &emit, true) {
                        Ok(engine) => loaded = Some(engine),
                        Err(error) => {
                            let _ = reply.send(Err(format!("{error:#}")));
                            continue;
                        }
                    }
                }
                let engine = loaded.as_ref().expect("engine loaded");
                let mut speech_clips = Vec::new();
                let mut failed = None;
                for (index, clip) in clips.iter().enumerate() {
                    if clip.is_empty() {
                        failed = Some(format!("第 {} 段是空的", index + 1));
                        break;
                    }
                    engine.vad.reset();
                    let joined = gate::join_speech(gate::extract_speech(&engine.vad, clip));
                    if joined.is_empty() {
                        failed = Some(format!("第 {} 段没有检测到语音", index + 1));
                        break;
                    }
                    speech_clips.push(joined);
                }
                if let Some(error) = failed {
                    let _ = reply.send(Err(error));
                    continue;
                }
                if engine
                    .seg_tx
                    .send(RecogMsg::Enroll {
                        clips: speech_clips,
                        reply: reply.clone(),
                    })
                    .is_err()
                {
                    let _ = reply.send(Err("识别线程已退出".to_string()));
                }
            }
            Command::Exit => break,
        }
    }

    drop(mic);
    if let Some(engine) = loaded.take() {
        engine.shutdown();
    }
    recording.store(false, Ordering::Relaxed);
}

fn refresh_preroll(mic: &MicInput, preroll: &mut Vec<f32>, preroll_ms: u32) {
    if mic.take_dropped() > 0 {
        preroll.clear();
        return;
    }
    let mut chunk = Vec::new();
    mic.drain_into(&mut chunk);
    preroll.extend(chunk);
    trim_preroll(preroll, mic.sample_rate, preroll_ms);
}

fn trim_preroll(preroll: &mut Vec<f32>, sample_rate: u32, preroll_ms: u32) {
    let keep = (sample_rate as u64 * preroll_ms as u64 / 1_000) as usize;
    if preroll.len() > keep {
        preroll.drain(..preroll.len() - keep);
    }
}

fn load_engine(
    config: &SessionConfig,
    need_speaker: bool,
    need_asr: bool,
) -> Result<(RecognitionParts, Vad, Option<Voiceprint>, Option<String>)> {
    let store = Store::with_models_dir(config.home.clone(), config.models_dir.clone());
    let voiceprint = match &config.voiceprint {
        Some(path) => Some(Voiceprint::load(path)?),
        None => None,
    };
    let engine = Engine::new(EngineOptions {
        lib_dir: config.lib_dir.as_deref(),
        store: &store,
        language: config.language.as_deref(),
        threads: config.threads.max(1),
        need_vad: true,
        need_speaker: need_speaker || voiceprint.is_some(),
        need_asr,
    })?;
    let version = engine.sherpa_version();
    let (parts, vad) = engine.into_parts();
    let vad = vad.context("microphone mode needs the VAD model")?;
    Ok((parts, vad, voiceprint, version))
}

struct CaptureArgs<'a> {
    mic: &'a MicInput,
    vad: &'a Vad,
    seg_tx: &'a Sender<RecogMsg>,
    partial_tx: &'a Sender<PreviewMsg>,
    recording: &'a AtomicBool,
    cancelled: &'a AtomicBool,
    press_id: &'a AtomicU64,
    started_id: u64,
    commands: &'a Receiver<Command>,
    emit: &'a SharedEmit,
    strictness: GateThresholds,
    use_vad: bool,
    live_preview: bool,
    streaming: bool,
    speech_repair: bool,
    auto_stop_silence_ms: u32,
    short_hold_ms: u32,
    tail_grace_ms: u32,
    long_dictation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureFollowup {
    Continue,
    Unload,
    Exit,
}

fn poll_capture_commands(
    commands: &Receiver<Command>,
    recording: &AtomicBool,
    cancelled: &AtomicBool,
    started_id: u64,
) -> CaptureFollowup {
    let mut followup = CaptureFollowup::Continue;
    loop {
        match commands.try_recv() {
            // A newer press already armed recording; leave that Start for the
            // worker after this capture winds down.
            Ok(Command::Start) => {}
            Ok(Command::Stop(stopped_id)) => {
                if stopped_id == started_id {
                    recording.store(false, Ordering::Relaxed);
                }
            }
            Ok(Command::Cancel(stopped_id)) => {
                if stopped_id == started_id {
                    cancelled.store(true, Ordering::Relaxed);
                    recording.store(false, Ordering::Relaxed);
                }
            }
            Ok(Command::Unload) => {
                recording.store(false, Ordering::Relaxed);
                followup = CaptureFollowup::Unload;
            }
            Ok(Command::Enroll { reply, .. }) => {
                let _ = reply.send(Err("请先结束当前听写再生成声纹".to_string()));
            }
            Ok(Command::Exit) | Err(TryRecvError::Disconnected) => {
                recording.store(false, Ordering::Relaxed);
                return CaptureFollowup::Exit;
            }
            Err(TryRecvError::Empty) => return followup,
        }
    }
}

fn capture(args: CaptureArgs<'_>) -> Result<CaptureFollowup> {
    let CaptureArgs {
        mic,
        vad,
        seg_tx,
        partial_tx,
        recording,
        cancelled,
        press_id,
        started_id,
        commands,
        emit,
        strictness,
        use_vad,
        live_preview,
        streaming,
        speech_repair,
        auto_stop_silence_ms,
        short_hold_ms,
        tail_grace_ms,
        long_dictation,
    } = args;

    let mut resampler = StreamResampler::new(mic.sample_rate, TARGET_RATE);
    vad.reset();
    let mut stream_chunks = StreamChunker::new();
    if streaming {
        let _ = partial_tx.send(PreviewMsg::Reset);
    }

    let mut partial_buffer = TrimBuffer::new(PARTIAL_WINDOW_SECONDS);
    let mut session_audio = TrimBuffer::new(VAD_BUFFER_SECONDS);
    let mut raw = Vec::new();
    let mut chunk = Vec::new();
    let mut last_partial = Instant::now();
    let mut last_preview_len = 0usize;
    let mut speaking = false;
    let mut last_segment_end: Option<usize> = None;
    // Whether any VAD segment of this capture reached the recognizer. The
    // whole-session fallback only runs when nothing was forwarded, so the
    // same audio can never be transcribed twice (the old check on the
    // worker's emitted count raced with queued segments and produced
    // duplicated text).
    let mut forwarded_any = false;
    let mut followup = CaptureFollowup::Continue;
    let hold_started = Instant::now();
    let mut heard_speech = false;
    let mut quiet_ms: u32 = 0;
    let mut silence_peak = 0.0f32;
    let mut speech_gate = RmsGate::default();
    let mut auto_stopped = false;

    while recording.load(Ordering::Relaxed) && press_id.load(Ordering::Relaxed) == started_id {
        match poll_capture_commands(commands, recording, cancelled, started_id) {
            CaptureFollowup::Continue => {}
            other => {
                followup = other;
                break;
            }
        }
        if let Some(message) = mic.take_error() {
            // The stream is dead (device unplugged, driver reset). End this
            // capture with the audio collected so far; the next press picks
            // the current default device again.
            emit_event(emit, Event::Error(format!("麦克风流错误：{message}")));
            break;
        }
        let dropped = mic.take_dropped();
        if dropped > 0 {
            emit_event(
                emit,
                Event::Error(format!("麦克风缓冲已满，丢掉了 {dropped} 个采样")),
            );
        }

        mic.wait_drain_into(IDLE_TIMEOUT, &mut raw);
        if press_id.load(Ordering::Relaxed) != started_id {
            mic.unread(&mut raw);
            break;
        }

        resampler.push_into(&raw, &mut chunk);
        if !chunk.is_empty() {
            let was_speaking = speaking;
            if use_vad {
                vad.accept(&chunk);
                speaking = vad.detected();
            } else {
                speaking = true;
            }

            session_audio.push(&chunk);

            if auto_stop_silence_ms > 0 {
                let chunk_ms = (chunk.len() as u32 * 1000) / TARGET_RATE;
                let voiced = if use_vad {
                    speaking
                } else {
                    speech_gate.observe(&chunk);
                    let rms = chunk_rms(&chunk);
                    silence_peak = silence_peak.max(rms);
                    speech_gate.allows_preview() && rms > 0.008_f32.max(silence_peak * 0.08)
                };
                if voiced {
                    heard_speech = true;
                    quiet_ms = 0;
                } else {
                    quiet_ms = quiet_ms.saturating_add(chunk_ms);
                    if quiet_ms >= silence_stop_limit(auto_stop_silence_ms, heard_speech) {
                        auto_stopped = true;
                        emit_event(emit, Event::Status("静音后自动停止".to_string()));
                        break;
                    }
                }
            } else if speaking {
                heard_speech = true;
            }

            if streaming && !chunk.is_empty() {
                send_stream_audio(partial_tx, &mut stream_chunks, &chunk);
            }

            if speaking {
                if !was_speaking {
                    partial_buffer.clear();
                    last_partial = Instant::now();
                    last_preview_len = 0;
                }
                partial_buffer.push(&chunk);
            }

            if use_vad && !speech_repair && !long_dictation && !short_utterance(&session_audio) {
                let forwarded = forward_segments(
                    vad,
                    seg_tx,
                    &mut last_segment_end,
                    strictness.continue_threshold,
                    strictness.threshold,
                )?;
                if forwarded && streaming {
                    stream_chunks.realign();
                    let _ = partial_tx.send(PreviewMsg::Reset);
                }
                forwarded_any |= forwarded;
            }
        }

        if live_preview
            && !streaming
            && speaking
            && last_partial.elapsed() >= PARTIAL_INTERVAL
            && partial_buffer.len() >= (PARTIAL_MIN_SECONDS * TARGET_RATE as f32) as usize
            && partial_buffer.len()
                >= last_preview_len + (PARTIAL_GROW_SECONDS * TARGET_RATE as f32) as usize
        {
            last_partial = Instant::now();
            last_preview_len = partial_buffer.len();
            let slice = partial_buffer.as_slice();
            let keep = (PREVIEW_DECODE_SECONDS * TARGET_RATE as f32) as usize;
            let start = slice.len().saturating_sub(keep);
            let snapshot = slice[start..].to_vec();
            // The recognizer drains this channel and keeps only the newest
            // snapshot, so previews never pile up or block audio consumption.
            let _ = partial_tx.send(PreviewMsg::Snapshot(snapshot));
        }
    }

    if cancelled.load(Ordering::Relaxed) && press_id.load(Ordering::Relaxed) == started_id {
        let (done_tx, done_rx) = mpsc::channel::<()>();
        if seg_tx.send(RecogMsg::Discard { done: done_tx }).is_err() {
            bail!("识别线程已退出");
        }
        let _ = done_rx.recv_timeout(Duration::from_secs(5));
        vad.reset();
        return Ok(followup);
    }

    collect_tail(
        mic,
        &mut resampler,
        vad,
        &mut partial_buffer,
        &mut session_audio,
        &mut raw,
        &mut chunk,
        use_vad,
        emit,
        press_id,
        started_id,
        cancelled,
        streaming && live_preview,
        partial_tx,
        &mut stream_chunks,
        hold_started.elapsed(),
        short_hold_ms,
        tail_grace_ms,
        auto_stopped,
    );
    maybe_write_session_wav(session_audio.as_slice());

    if cancelled.load(Ordering::Relaxed) && press_id.load(Ordering::Relaxed) == started_id {
        let (done_tx, done_rx) = mpsc::channel::<()>();
        if seg_tx.send(RecogMsg::Discard { done: done_tx }).is_err() {
            bail!("识别线程已退出");
        }
        let _ = done_rx.recv_timeout(Duration::from_secs(5));
        vad.reset();
        return Ok(followup);
    }

    // Short utterances (a single word) transcribe far better as one whole
    // clip, with their natural pauses, than as a VAD-trimmed fragment; the
    // whole-session fallback at Finish below handles those directly.
    if use_vad && !speech_repair && !long_dictation && !short_utterance(&session_audio) {
        vad.flush();
        let forwarded = forward_segments(
            vad,
            seg_tx,
            &mut last_segment_end,
            strictness.continue_threshold,
            strictness.threshold,
        )?;
        if forwarded && streaming {
            stream_chunks.realign();
            let _ = partial_tx.send(PreviewMsg::Reset);
        }
        forwarded_any |= forwarded;
    }
    if streaming {
        if let Some(rest) = stream_chunks.flush() {
            let _ = partial_tx.send(PreviewMsg::Audio(rest));
        }
    }

    // When no segment was forwarded, fall back to recognizing the whole
    // session audio (up to the 30s window) in one pass.
    let fallback = if !forwarded_any {
        let audio = if session_audio.len() >= (TARGET_RATE as usize * 2 / 5) {
            session_audio.as_slice().to_vec()
        } else {
            partial_buffer.as_slice().to_vec()
        };
        if audio.len() >= (TARGET_RATE as usize / 4) {
            Some(audio)
        } else {
            None
        }
    } else {
        None
    };

    let (done_tx, done_rx) = mpsc::channel::<()>();
    if seg_tx
        .send(RecogMsg::Finish {
            fallback,
            gate_threshold: strictness.threshold,
            done: done_tx,
        })
        .is_err()
    {
        bail!("识别线程已退出");
    }
    // Wait for the recognizer to flush pending finals so they are emitted
    // before the Stopped event.
    let _ = done_rx.recv_timeout(Duration::from_secs(30));

    vad.reset();
    Ok(followup)
}

/// Keep reading the microphone briefly after release so the last syllable is
/// not cut off; silence ends the wait early, audio extends it a little.
fn collect_tail(
    mic: &MicInput,
    resampler: &mut StreamResampler,
    vad: &Vad,
    partial_buffer: &mut TrimBuffer,
    session_audio: &mut TrimBuffer,
    raw: &mut Vec<f32>,
    chunk: &mut Vec<f32>,
    use_vad: bool,
    emit: &SharedEmit,
    press_id: &AtomicU64,
    started_id: u64,
    cancelled: &AtomicBool,
    streaming: bool,
    partial_tx: &Sender<PreviewMsg>,
    stream_chunks: &mut StreamChunker,
    held_for: Duration,
    short_hold_ms: u32,
    tail_grace_ms: u32,
    force_drain: bool,
) {
    let short_hold = if short_hold_ms == 0 {
        SHORT_HOLD
    } else {
        Duration::from_millis(short_hold_ms as u64)
    };
    let short_tail = if tail_grace_ms == 0 {
        SHORT_TAIL_LIMIT
    } else {
        Duration::from_millis(tail_grace_ms as u64)
    };
    let short = !force_drain && short_hold_ms > 0 && held_for < short_hold;
    let tail_limit = if short {
        short_tail.max(LONG_TAIL_LIMIT)
    } else {
        LONG_TAIL_LIMIT
    };
    if short {
        emit_event(emit, Event::Status("松手太快，正在补录尾音".to_string()));
    }
    let hard_deadline = Instant::now() + tail_limit;
    let mut quiet_ms: u32 = 0;
    let mut peak = 0.0f32;
    while Instant::now() < hard_deadline && press_id.load(Ordering::Relaxed) == started_id {
        if cancelled.load(Ordering::Relaxed) {
            break;
        }
        if mic.take_error().is_some() {
            break;
        }
        let dropped = mic.take_dropped();
        if dropped > 0 {
            emit_event(
                emit,
                Event::Error(format!("麦克风缓冲已满，丢掉了 {dropped} 个采样")),
            );
        }
        mic.wait_drain_into(TAIL_STEP, raw);
        // A newer press may have started while this wait was blocked. Leave
        // those samples for the next capture instead of folding them into the
        // utterance that just ended.
        if press_id.load(Ordering::Relaxed) != started_id {
            mic.unread(raw);
            break;
        }
        if raw.is_empty() {
            break;
        }
        resampler.push_into(raw, chunk);
        if chunk.is_empty() {
            continue;
        }
        let rms = chunk_rms(chunk);
        peak = peak.max(rms);
        let active = if use_vad {
            vad.accept(chunk);
            vad.detected() && rms > 0.008_f32.max(peak * 0.08)
        } else {
            rms > 0.008_f32.max(peak * 0.08)
        };
        partial_buffer.push(chunk);
        session_audio.push(chunk);
        if streaming && !chunk.is_empty() {
            send_stream_audio(partial_tx, stream_chunks, chunk);
        }
        if active {
            quiet_ms = 0;
        } else {
            // Once the audio goes quiet the tail ends, so a normal release
            // adds a short pause instead of a fixed multi-hundred-ms wait.
            quiet_ms += (chunk.len() as u32 * 1000) / TARGET_RATE;
            if quiet_ms >= TAIL_QUIET_MS {
                break;
            }
        }
    }

    if cancelled.load(Ordering::Relaxed) {
        return;
    }
    resampler.flush_into(chunk);
    if !chunk.is_empty() {
        if use_vad {
            vad.accept(chunk);
        }
        partial_buffer.push(chunk);
        session_audio.push(chunk);
        if streaming {
            send_stream_audio(partial_tx, stream_chunks, chunk);
        }
    }
    if streaming {
        if let Some(rest) = stream_chunks.flush() {
            let _ = partial_tx.send(PreviewMsg::Audio(rest));
        }
    }
}

/// Silence needed before toggle auto-stop. No speech yet waits at least 3 s.
pub fn silence_stop_limit(threshold_ms: u32, heard_speech: bool) -> u32 {
    if heard_speech {
        threshold_ms
    } else {
        threshold_ms.max(3_000)
    }
}

/// Whether a chunk carries speech-level energy (used when VAD is off).
fn chunk_rms(chunk: &[f32]) -> f32 {
    if chunk.is_empty() {
        return 0.0;
    }
    let energy: f32 = chunk.iter().map(|value| value * value).sum::<f32>() / chunk.len() as f32;
    energy.sqrt()
}

/// Audio window that trims its front lazily: samples that fall out of the
/// window are only compacted (memmoved) once they pile up past a threshold,
/// instead of shifting the whole multi-second buffer on every microphone
/// callback.
struct TrimBuffer {
    samples: Vec<f32>,
    /// Samples logically dropped from the front but not yet compacted away.
    dropped: usize,
    limit: usize,
}

impl TrimBuffer {
    /// Compact once at least this much dead prefix has accumulated.
    const COMPACT_THRESHOLD: usize = TARGET_RATE as usize;

    fn new(seconds: f32) -> Self {
        Self {
            samples: Vec::new(),
            dropped: 0,
            limit: (seconds * TARGET_RATE as f32) as usize,
        }
    }

    fn push(&mut self, chunk: &[f32]) {
        self.samples.extend_from_slice(chunk);
        let logical = self.samples.len() - self.dropped;
        if logical > self.limit {
            self.dropped += logical - self.limit;
            if self.dropped >= Self::COMPACT_THRESHOLD {
                self.samples.drain(0..self.dropped);
                self.dropped = 0;
            }
        }
    }

    fn len(&self) -> usize {
        self.samples.len() - self.dropped
    }

    fn as_slice(&self) -> &[f32] {
        &self.samples[self.dropped..]
    }

    fn clear(&mut self) {
        self.samples.clear();
        self.dropped = 0;
    }
}

/// Whether the capture so far is a short single-utterance attempt.
fn short_utterance(session_audio: &TrimBuffer) -> bool {
    session_audio.len() < (SHORT_UTTERANCE_SECONDS * TARGET_RATE as f32) as usize
}

fn maybe_write_session_wav(samples: &[f32]) {
    if !cfg!(debug_assertions) || std::env::var_os("LOCAL_VOICE_CAPTURE_WAV").is_none() {
        return;
    }
    if samples.is_empty() {
        return;
    }
    let Some(base) = std::env::var_os("LOCAL_VOICE_HOME").or_else(|| std::env::var_os("APPDATA"))
    else {
        return;
    };
    let mut home = PathBuf::from(base);
    if std::env::var_os("LOCAL_VOICE_HOME").is_none() {
        home = home.join("local-voice");
    }
    let _ = std::fs::create_dir_all(&home);
    let _ = crate::audio::write_wav(&home.join("session_audio.wav"), samples, TARGET_RATE);
}

fn forward_segments(
    vad: &Vad,
    seg_tx: &Sender<RecogMsg>,
    last_segment_end: &mut Option<usize>,
    continue_threshold: f32,
    threshold: f32,
) -> Result<bool> {
    let mut sent = false;
    while !vad.is_empty() {
        let Some(segment) = vad.front() else {
            break;
        };
        vad.pop();

        if segment.samples.len() < (TARGET_RATE as usize / 4) {
            continue;
        }

        let start = segment.start.max(0) as usize;
        let continuous = last_segment_end
            .map(|end| start <= end + CONTINUE_GAP_SAMPLES)
            .unwrap_or(false);
        let gate = if continuous {
            continue_threshold
        } else {
            threshold
        };
        *last_segment_end = Some(start + segment.samples.len());

        if seg_tx
            .send(RecogMsg::Segment {
                samples: segment.samples,
                threshold: gate,
            })
            .is_err()
        {
            bail!("识别线程已退出");
        }
        sent = true;
    }
    Ok(sent)
}

fn recognition_worker(
    parts: RecognitionParts,
    streaming: Option<OnlineRecognizer>,
    dictionary: SharedDictionary,
    context_terms: SharedContext,
    polish: SharedPolish,
    live_preview: bool,
    long_dictation: bool,
    pause_precompute: bool,
    conservative_tail: bool,
    voiceprint: Option<Voiceprint>,
    emit: SharedEmit,
    seg_rx: Receiver<RecogMsg>,
    partial_rx: Receiver<PreviewMsg>,
) {
    let mut partial_shown = false;
    let initial_polish = read_polish(&polish);
    let mut stream = match streaming.as_ref().map(|recognizer| {
        open_stream(
            recognizer,
            &dictionary,
            &context_terms,
            &initial_polish.letter_words,
            initial_polish.letter_hotwords,
        )
    }) {
        Some(Ok(stream)) => Some(stream),
        Some(Err(error)) => {
            emit_event(&emit, Event::Error(format!("无法创建 X-ASR 流：{error:#}")));
            None
        }
        None => None,
    };
    let mut decode = StreamDecode::new(long_dictation, pause_precompute, conservative_tail);

    loop {
        // A pending segment or finish always jumps ahead of preview
        // inference: once the capture ends, the finish must not wait behind
        // a preview whose result is about to be cleared anyway.
        let polish_now = read_polish(&polish);
        match seg_rx.try_recv() {
            Ok(message) => {
                if !handle_message(
                    message,
                    &parts,
                    &dictionary,
                    &context_terms,
                    &polish_now,
                    voiceprint.as_ref(),
                    &emit,
                    &mut partial_shown,
                    &partial_rx,
                    &mut stream,
                    streaming.as_ref(),
                    &mut decode,
                ) {
                    break;
                }
                continue;
            }
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }

        if stream.is_some() {
            if !drain_streaming_preview(
                &partial_rx,
                &mut stream,
                streaming.as_ref(),
                &dictionary,
                &context_terms,
                &polish_now,
                live_preview,
                &emit,
                &mut partial_shown,
                &mut decode,
            ) {
                // Channel closed.
            }
        } else if live_preview {
            // Previews are best-effort: process only the newest snapshot.
            let mut latest_partial = None;
            while let Ok(message) = partial_rx.try_recv() {
                if let PreviewMsg::Snapshot(buffer) = message {
                    latest_partial = Some(buffer);
                }
            }
            if let Some(buffer) = latest_partial {
                if buffer.len() < (PARTIAL_MIN_SECONDS * TARGET_RATE as f32) as usize {
                    continue;
                }
                let preview = parts.transcribe_buffer(&buffer, TARGET_RATE);
                // A final segment or finish may have arrived while the preview
                // was decoding. Prefer that result and drop the stale draft.
                match seg_rx.try_recv() {
                    Ok(message) => {
                        if !handle_message(
                            message,
                            &parts,
                            &dictionary,
                            &context_terms,
                            &polish_now,
                            voiceprint.as_ref(),
                            &emit,
                            &mut partial_shown,
                            &partial_rx,
                            &mut stream,
                            streaming.as_ref(),
                            &mut decode,
                        ) {
                            break;
                        }
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => break,
                    Err(TryRecvError::Empty) => {}
                }
                if let Ok(raw) = preview {
                    let text = polish_text(&dictionary, &polish_now, &raw, false);
                    if !text.is_empty() {
                        partial_shown = true;
                        emit_event(&emit, Event::Partial(text));
                    }
                }
            }
        }

        match seg_rx.recv_timeout(Duration::from_millis(if stream.is_some() {
            20
        } else {
            100
        })) {
            Ok(message) => {
                if !handle_message(
                    message,
                    &parts,
                    &dictionary,
                    &context_terms,
                    &polish_now,
                    voiceprint.as_ref(),
                    &emit,
                    &mut partial_shown,
                    &partial_rx,
                    &mut stream,
                    streaming.as_ref(),
                    &mut decode,
                ) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn drain_streaming_preview(
    partial_rx: &Receiver<PreviewMsg>,
    stream: &mut Option<OnlineStream>,
    recognizer: Option<&OnlineRecognizer>,
    dictionary: &SharedDictionary,
    context_terms: &SharedContext,
    polish: &PolishOptions,
    live_preview: bool,
    emit: &SharedEmit,
    partial_shown: &mut bool,
    decode: &mut StreamDecode,
) -> bool {
    let mut fed = false;
    let mut heard = Vec::new();
    loop {
        match partial_rx.try_recv() {
            Ok(PreviewMsg::Reset) => {
                reopen_stream(
                    stream,
                    recognizer,
                    dictionary,
                    context_terms,
                    &polish.letter_words,
                    polish.letter_hotwords,
                );
                decode.reset_utterance();
                clear_partial(emit, partial_shown);
                fed = false;
                heard.clear();
            }
            Ok(PreviewMsg::Audio(chunk)) => {
                if !chunk.is_empty() {
                    decode.rms.observe(&chunk);
                    decode.long.observe(&chunk);
                    if let Some(stream) = stream.as_ref() {
                        stream.accept(&chunk, TARGET_RATE as i32);
                        fed = true;
                    }
                    heard.extend_from_slice(&chunk);
                }
            }
            Ok(PreviewMsg::Snapshot(_)) => {}
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => return false,
        }
    }
    if fed {
        let Some(current) = stream.as_ref() else {
            return true;
        };
        current.decode_ready();
        let raw = current.text().trim().to_string();
        if decode.pause_precompute {
            let changed = raw != decode.last_raw;
            decode.pause.observe(&heard, changed, &raw, false, || {
                finish_text(dictionary, polish, &raw)
            });
        }
        decode.last_raw = raw.clone();
        if decode.long.should_split(&raw, current.is_endpoint()) {
            decode.long.commit(&raw);
            decode.pause.reset();
            decode.last_raw.clear();
            reopen_stream(
                stream,
                recognizer,
                dictionary,
                context_terms,
                &polish.letter_words,
                polish.letter_hotwords,
            );
        }
        let preview_raw = decode.long.finish_raw(&decode.last_raw);
        let text = polish_text(dictionary, polish, preview_raw.trim(), false);
        if text != decode.last_text {
            decode.last_text = text.clone();
            if !live_preview {
                // Keep decoding so the final still has a complete stream.
            } else if !decode.rms.allows_preview() {
                // Quiet audio still feeds the decoder; the draft waits for speech.
            } else if text.is_empty() {
                clear_partial(emit, partial_shown);
            } else {
                *partial_shown = true;
                emit_event(emit, Event::Partial(text));
            }
        }
    }
    true
}

fn reopen_stream(
    stream: &mut Option<OnlineStream>,
    recognizer: Option<&OnlineRecognizer>,
    dictionary: &SharedDictionary,
    context_terms: &SharedContext,
    extra: &[String],
    letter_hotwords: bool,
) {
    let Some(recognizer) = recognizer else {
        *stream = None;
        return;
    };
    match open_stream(
        recognizer,
        dictionary,
        context_terms,
        extra,
        letter_hotwords,
    ) {
        Ok(next) => *stream = Some(next),
        Err(_) => {
            if let Some(current) = stream.as_ref() {
                current.reset();
            }
        }
    }
}

/// Handle one queued recognition request. Returns false when the worker should
/// stop (the recognizer failed).
fn handle_message(
    message: RecogMsg,
    parts: &RecognitionParts,
    dictionary: &SharedDictionary,
    context_terms: &SharedContext,
    polish: &PolishOptions,
    voiceprint: Option<&Voiceprint>,
    emit: &SharedEmit,
    partial_shown: &mut bool,
    partial_rx: &Receiver<PreviewMsg>,
    stream: &mut Option<OnlineStream>,
    recognizer: Option<&OnlineRecognizer>,
    decode: &mut StreamDecode,
) -> bool {
    match message {
        RecogMsg::Segment { samples, threshold } => {
            if samples.len() < (TARGET_RATE as usize / 4) {
                return true;
            }
            if !gate_allows(parts, voiceprint, threshold, &samples) {
                emit_event(emit, Event::Status("声纹不匹配，已忽略这段".to_string()));
                reopen_stream(
                    stream,
                    recognizer,
                    dictionary,
                    context_terms,
                    &polish.letter_words,
                    polish.letter_hotwords,
                );
                decode.reset_utterance();
                return true;
            }
            let text = if let Some(current) = stream.as_ref() {
                finalize_stream_text(current, partial_rx, dictionary, polish, decode)
            } else {
                match parts.transcribe_buffer(&samples, TARGET_RATE) {
                    Ok(raw) => finish_text(dictionary, polish, &raw),
                    Err(error) => {
                        emit_event(emit, Event::Error(format!("{error:#}")));
                        return false;
                    }
                }
            };
            clear_partial(emit, partial_shown);
            reopen_stream(
                stream,
                recognizer,
                dictionary,
                context_terms,
                &polish.letter_words,
                polish.letter_hotwords,
            );
            decode.reset_utterance();
            if !text.is_empty() {
                emit_event(emit, Event::Final(text));
            }
            true
        }
        RecogMsg::Finish {
            fallback,
            gate_threshold,
            done,
        } => {
            if let Some(audio) = fallback {
                if !gate_allows(parts, voiceprint, gate_threshold, &audio) {
                    emit_event(emit, Event::Status("声纹不匹配，已忽略这段".to_string()));
                } else if let Some(current) = stream.as_ref() {
                    let text =
                        finalize_stream_text(current, partial_rx, dictionary, polish, decode);
                    clear_partial(emit, partial_shown);
                    if !text.is_empty() {
                        emit_event(emit, Event::Final(text));
                    }
                } else {
                    match parts.transcribe_buffer(&audio, TARGET_RATE) {
                        Ok(raw) => {
                            let text = finish_text(dictionary, polish, &raw);
                            clear_partial(emit, partial_shown);
                            if !text.is_empty() {
                                emit_event(emit, Event::Final(text));
                            }
                        }
                        Err(error) => {
                            emit_event(emit, Event::Error(format!("{error:#}")));
                        }
                    }
                }
            } else if let Some(current) = stream.as_ref() {
                let text = finalize_stream_text(current, partial_rx, dictionary, polish, decode);
                if !text.is_empty() {
                    clear_partial(emit, partial_shown);
                    emit_event(emit, Event::Final(text));
                }
            }
            // Any preview snapshot still queued predates the finish; drop it
            // so a stale preview cannot resurrect after the final text.
            while partial_rx.try_recv().is_ok() {}
            reopen_stream(
                stream,
                recognizer,
                dictionary,
                context_terms,
                &polish.letter_words,
                polish.letter_hotwords,
            );
            decode.reset_utterance();
            clear_partial(emit, partial_shown);
            let _ = done.send(());
            true
        }
        RecogMsg::Discard { done } => {
            while partial_rx.try_recv().is_ok() {}
            reopen_stream(
                stream,
                recognizer,
                dictionary,
                context_terms,
                &polish.letter_words,
                polish.letter_hotwords,
            );
            decode.reset_utterance();
            clear_partial(emit, partial_shown);
            let _ = done.send(());
            true
        }
        RecogMsg::Enroll { clips, reply } => {
            let Some(extractor) = &parts.extractor else {
                let _ = reply.send(Err("声纹模型未加载".to_string()));
                return true;
            };
            match gate::build_enrollment(extractor, &clips, TARGET_RATE) {
                Ok(print) => {
                    let _ = reply.send(Ok(print));
                }
                Err(error) => {
                    let _ = reply.send(Err(format!("{error:#}")));
                }
            }
            true
        }
    }
}

fn clear_partial(emit: &SharedEmit, partial_shown: &mut bool) {
    if *partial_shown {
        emit_event(emit, Event::Partial(String::new()));
        *partial_shown = false;
    }
}

fn gate_allows(
    parts: &RecognitionParts,
    voiceprint: Option<&Voiceprint>,
    threshold: f32,
    samples: &[f32],
) -> bool {
    let Some(print) = voiceprint else {
        return true;
    };
    let Some(extractor) = &parts.extractor else {
        return true;
    };
    // A single short word gives an unreliable speaker embedding, which was
    // rejecting even the owner's own "hello"/"hi"/"claude". Only gate clips
    // that carry enough speech for the score to mean something.
    if !gate::enough_speech_for_gate(samples, TARGET_RATE) {
        return true;
    }
    match extractor.embed(samples) {
        Some(embedding) => print.score(&embedding) >= threshold,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rms_gate_needs_two_of_the_last_three_windows() {
        let mut gate = RmsGate::default();
        let quiet = vec![0.0f32; RmsGate::CHUNK];
        let loud = vec![0.2f32; RmsGate::CHUNK];
        gate.observe(&quiet);
        assert!(!gate.allows_preview());
        gate.observe(&loud);
        assert!(!gate.allows_preview());
        gate.observe(&loud);
        assert!(gate.allows_preview());
        gate.observe(&quiet);
        gate.observe(&quiet);
        assert!(!gate.allows_preview());
    }

    #[test]
    fn preroll_keeps_only_the_latest_window() {
        let mut preroll: Vec<f32> = (0..20).map(|value| value as f32).collect();
        trim_preroll(&mut preroll, 1_000, 10);
        assert_eq!(
            preroll,
            (10..20).map(|value| value as f32).collect::<Vec<_>>()
        );
    }

    #[test]
    fn startup_chunks_begin_with_thirty_milliseconds() {
        let mut chunker = StreamChunker::new();
        let first = chunker.push(&vec![0.1; STARTUP_CHUNK]);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].len(), STARTUP_CHUNK);
        let second = chunker.push(&vec![0.1; STREAM_CHUNK]);
        assert_eq!(second[0].len(), STREAM_CHUNK);
        let mut fed = STARTUP_CHUNK + STREAM_CHUNK;
        while fed + STREAM_CHUNK < STARTUP_SAMPLES {
            let blocks = chunker.push(&vec![0.1; STREAM_CHUNK]);
            assert_eq!(blocks[0].len(), STREAM_CHUNK);
            fed += STREAM_CHUNK;
        }
        let align = STARTUP_SAMPLES - fed;
        let blocks = chunker.push(&vec![0.1; align]);
        assert_eq!(blocks[0].len(), align);
        let later = chunker.push(&vec![0.1; STREAM_CHUNK]);
        assert_eq!(later[0].len(), STREAM_CHUNK);
    }

    #[test]
    fn silence_stop_waits_three_seconds_before_speech() {
        assert_eq!(silence_stop_limit(800, false), 3_000);
        assert_eq!(silence_stop_limit(4_000, false), 4_000);
        assert_eq!(silence_stop_limit(800, true), 800);
    }
}
