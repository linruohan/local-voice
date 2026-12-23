use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

use crate::abi::Vad;
use crate::audio::{StreamResampler, TARGET_RATE};
use crate::capture::MicInput;
use crate::dictionary::Dictionary;
use crate::gate::{self, GateThresholds, Voiceprint};
use crate::models::Store;
use crate::pipeline::{
    default_threads, Engine, EngineOptions, RecognitionParts, SHORT_UTTERANCE_SECONDS,
    VAD_BUFFER_SECONDS,
};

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
const TAIL_QUIET_MS: u32 = 240;
const TAIL_HARD_LIMIT: Duration = Duration::from_millis(1_200);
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
        }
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

pub struct Session {
    commands: Sender<Command>,
    recording: Arc<AtomicBool>,
    press_id: Arc<AtomicU64>,
    dictionary: SharedDictionary,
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
        let press_id = Arc::new(AtomicU64::new(0));
        let press_flag = Arc::clone(&press_id);
        let dictionary = Arc::clone(&config.dictionary);
        let shared: SharedEmit = Arc::new(Mutex::new(Box::new(emit)));
        let shared_thread = Arc::clone(&shared);
        let handle = std::thread::spawn(move || {
            worker(config, receiver, flag, press_flag, shared_thread);
        });
        let session = Self {
            commands,
            recording,
            press_id,
            dictionary,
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

    pub fn press(&self) {
        // Arm immediately so a late Stopped from the previous turn cannot look
        // like this new capture has already finished.
        self.press_id.fetch_add(1, Ordering::Relaxed);
        self.recording.store(true, Ordering::Relaxed);
        let _ = self.commands.send(Command::Start);
    }

    pub fn release(&self) {
        let stopped_id = self.press_id.load(Ordering::Relaxed);
        self.recording.store(false, Ordering::Relaxed);
        let _ = self.commands.send(Command::Stop(stopped_id));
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
    Enroll {
        clips: Vec<Vec<f32>>,
        reply: Sender<std::result::Result<Voiceprint, String>>,
    },
}

struct LoadedEngine {
    vad: Vad,
    seg_tx: Sender<RecogMsg>,
    partial_tx: Sender<Vec<f32>>,
    recog: Option<JoinHandle<()>>,
    has_speaker: bool,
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
    emit: &SharedEmit,
    need_speaker: bool,
) -> Result<LoadedEngine> {
    emit_event(emit, Event::Status("正在加载模型…".to_string()));
    let (parts, vad, voiceprint, version) = load_engine(config, need_speaker)?;
    let (seg_tx, seg_rx) = mpsc::channel::<RecogMsg>();
    let (partial_tx, partial_rx) = mpsc::channel::<Vec<f32>>();
    let dictionary = Arc::clone(&config.dictionary);
    let emit_thread = Arc::clone(emit);
    let recog = std::thread::Builder::new()
        .name("local-voice-recognize".to_string())
        .spawn(move || {
            recognition_worker(
                parts,
                dictionary,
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
    })
}

fn worker(
    config: SessionConfig,
    commands: Receiver<Command>,
    recording: Arc<AtomicBool>,
    press_id: Arc<AtomicU64>,
    emit: SharedEmit,
) {
    let mut loaded: Option<LoadedEngine> = None;

    loop {
        let command = match commands.recv() {
            Ok(command) => command,
            Err(_) => break,
        };
        match command {
            Command::Start => {
                let mut exit_worker = false;
                // Keep the stream open across a quick repress so the next
                // utterance does not lose its first syllable to WASAPI reopen.
                let mut mic: Option<MicInput> = None;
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
                        match spawn_engine(&config, &emit, config.voiceprint.is_some()) {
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
                        press_id: &press_id,
                        started_id,
                        commands: &commands,
                        emit: &emit,
                        strictness: config.strictness,
                        use_vad: config.use_vad,
                        live_preview: config.live_preview,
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
                drop(mic);
                if exit_worker {
                    break;
                }
            }
            Command::Stop(stopped_id) => {
                if press_id.load(Ordering::Relaxed) == stopped_id {
                    recording.store(false, Ordering::Relaxed);
                }
            }
            Command::Unload => {
                recording.store(false, Ordering::Relaxed);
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
                    match spawn_engine(&enroll_config, &emit, true) {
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

    if let Some(engine) = loaded.take() {
        engine.shutdown();
    }
    recording.store(false, Ordering::Relaxed);
}

fn load_engine(
    config: &SessionConfig,
    need_speaker: bool,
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
    partial_tx: &'a Sender<Vec<f32>>,
    recording: &'a AtomicBool,
    press_id: &'a AtomicU64,
    started_id: u64,
    commands: &'a Receiver<Command>,
    emit: &'a SharedEmit,
    strictness: GateThresholds,
    use_vad: bool,
    live_preview: bool,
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
        press_id,
        started_id,
        commands,
        emit,
        strictness,
        use_vad,
        live_preview,
    } = args;

    let mut resampler = StreamResampler::new(mic.sample_rate, TARGET_RATE);
    vad.reset();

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

    while recording.load(Ordering::Relaxed) && press_id.load(Ordering::Relaxed) == started_id {
        match poll_capture_commands(commands, recording, started_id) {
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

            if speaking {
                if !was_speaking {
                    partial_buffer.clear();
                    last_partial = Instant::now();
                    last_preview_len = 0;
                }
                partial_buffer.push(&chunk);
            }

            if use_vad && !short_utterance(&session_audio) {
                forwarded_any |= forward_segments(
                    vad,
                    seg_tx,
                    &mut last_segment_end,
                    strictness.continue_threshold,
                    strictness.threshold,
                )?;
            }
        }

        if live_preview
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
            let _ = partial_tx.send(snapshot);
        }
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
    );

    // Short utterances (a single word) transcribe far better as one whole
    // clip, with their natural pauses, than as a VAD-trimmed fragment; the
    // whole-session fallback at Finish below handles those directly.
    if use_vad && !short_utterance(&session_audio) {
        vad.flush();
        forwarded_any |= forward_segments(
            vad,
            seg_tx,
            &mut last_segment_end,
            strictness.continue_threshold,
            strictness.threshold,
        )?;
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
) {
    let hard_deadline = Instant::now() + TAIL_HARD_LIMIT;
    let mut quiet_ms: u32 = 0;
    while Instant::now() < hard_deadline && press_id.load(Ordering::Relaxed) == started_id {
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
        let active = if use_vad {
            vad.accept(&chunk);
            vad.detected()
        } else {
            chunk_is_loud(&chunk)
        };
        partial_buffer.push(&chunk);
        session_audio.push(&chunk);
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

    resampler.flush_into(chunk);
    if !chunk.is_empty() {
        if use_vad {
            vad.accept(chunk);
        }
        partial_buffer.push(chunk);
        session_audio.push(chunk);
    }
}

/// Whether a chunk carries speech-level energy (used when VAD is off).
fn chunk_is_loud(chunk: &[f32]) -> bool {
    if chunk.is_empty() {
        return false;
    }
    let energy: f32 = chunk.iter().map(|value| value * value).sum::<f32>() / chunk.len() as f32;
    energy > 0.0004 // RMS above ~0.02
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
    dictionary: SharedDictionary,
    voiceprint: Option<Voiceprint>,
    emit: SharedEmit,
    seg_rx: Receiver<RecogMsg>,
    partial_rx: Receiver<Vec<f32>>,
) {
    let mut partial_shown = false;

    loop {
        // A pending segment or finish always jumps ahead of preview
        // inference: once the capture ends, the finish must not wait behind
        // a preview whose result is about to be cleared anyway.
        match seg_rx.try_recv() {
            Ok(message) => {
                if !handle_message(
                    message,
                    &parts,
                    &dictionary,
                    voiceprint.as_ref(),
                    &emit,
                    &mut partial_shown,
                    &partial_rx,
                ) {
                    break;
                }
                continue;
            }
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }

        // Previews are best-effort: process only the newest snapshot.
        let mut latest_partial = None;
        while let Ok(buffer) = partial_rx.try_recv() {
            latest_partial = Some(buffer);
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
                        voiceprint.as_ref(),
                        &emit,
                        &mut partial_shown,
                        &partial_rx,
                    ) {
                        break;
                    }
                    continue;
                }
                Err(TryRecvError::Disconnected) => break,
                Err(TryRecvError::Empty) => {}
            }
            if let Ok(raw) = preview {
                let text = read_dictionary(&dictionary).correct(&raw);
                if !text.is_empty() {
                    partial_shown = true;
                    emit_event(&emit, Event::Partial(text));
                }
            }
        }

        match seg_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(message) => {
                if !handle_message(
                    message,
                    &parts,
                    &dictionary,
                    voiceprint.as_ref(),
                    &emit,
                    &mut partial_shown,
                    &partial_rx,
                ) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// Handle one queued recognition request. Returns false when the worker should
/// stop (the recognizer failed).
fn handle_message(
    message: RecogMsg,
    parts: &RecognitionParts,
    dictionary: &SharedDictionary,
    voiceprint: Option<&Voiceprint>,
    emit: &SharedEmit,
    partial_shown: &mut bool,
    partial_rx: &Receiver<Vec<f32>>,
) -> bool {
    match message {
        RecogMsg::Segment { samples, threshold } => {
            if samples.len() < (TARGET_RATE as usize / 4) {
                return true;
            }
            if !gate_allows(parts, voiceprint, threshold, &samples) {
                emit_event(emit, Event::Status("声纹不匹配，已忽略这段".to_string()));
                return true;
            }
            let text = match parts.transcribe_buffer(&samples, TARGET_RATE) {
                Ok(raw) => read_dictionary(dictionary).correct(&raw),
                Err(error) => {
                    emit_event(emit, Event::Error(format!("{error:#}")));
                    return false;
                }
            };
            clear_partial(emit, partial_shown);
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
                } else {
                    match parts.transcribe_buffer(&audio, TARGET_RATE) {
                        Ok(raw) => {
                            let text = read_dictionary(dictionary).correct(&raw);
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
            }
            // Any preview snapshot still queued predates the finish; drop it
            // so a stale preview cannot resurrect after the final text.
            while partial_rx.try_recv().is_ok() {}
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
