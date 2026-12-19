use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::Sample;

use crate::abi::Vad;
use crate::audio::{StreamResampler, TARGET_RATE};
use crate::dictionary::Dictionary;
use crate::gate::{self, GateThresholds, Voiceprint};
use crate::models::Store;
use crate::pipeline::{
    default_threads, Engine, EngineOptions, RecognitionParts, SHORT_UTTERANCE_SECONDS,
    VAD_BUFFER_SECONDS,
};

const PARTIAL_INTERVAL: Duration = Duration::from_millis(450);
const IDLE_TIMEOUT: Duration = Duration::from_millis(50);
const PARTIAL_WINDOW_SECONDS: f32 = 12.0;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Start,
    Stop,
    Exit,
}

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
        let dictionary = Arc::clone(&config.dictionary);
        let shared: SharedEmit = Arc::new(Mutex::new(Box::new(emit)));
        let shared_thread = Arc::clone(&shared);
        let handle = std::thread::spawn(move || {
            worker(config, receiver, flag, shared_thread);
        });
        let session = Self {
            commands,
            recording,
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
        let _ = self.commands.send(Command::Start);
    }

    pub fn release(&self) {
        self.recording.store(false, Ordering::Relaxed);
        let _ = self.commands.send(Command::Stop);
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
        let _ = self.commands.send(Command::Exit);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Exit);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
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
}

fn worker(
    config: SessionConfig,
    commands: Receiver<Command>,
    recording: Arc<AtomicBool>,
    emit: SharedEmit,
) {
    emit_event(&emit, Event::Status("正在加载模型…".to_string()));

    let loaded = load_engine(&config);
    let (parts, vad, voiceprint, version) = match loaded {
        Ok(value) => value,
        Err(error) => {
            emit_event(&emit, Event::Error(format!("{error:#}")));
            return;
        }
    };
    emit_event(&emit, Event::Ready);
    if let Some(version) = version {
        emit_event(&emit, Event::Version(version));
    }

    // One resident recognition thread owns the recognizer and the speaker
    // extractor for the whole session lifetime.
    let (seg_tx, seg_rx) = mpsc::channel::<RecogMsg>();
    let (partial_tx, partial_rx) = mpsc::channel::<Vec<f32>>();
    {
        let dictionary = Arc::clone(&config.dictionary);
        let emit_thread = Arc::clone(&emit);
        let voiceprint_thread = voiceprint.clone();
        let spawned = std::thread::Builder::new()
            .name("local-voice-recognize".to_string())
            .spawn(move || {
                recognition_worker(
                    parts,
                    dictionary,
                    voiceprint_thread,
                    emit_thread,
                    seg_rx,
                    partial_rx,
                );
            });
        if spawned.is_err() {
            emit_event(&emit, Event::Error("无法启动识别线程".to_string()));
            return;
        }
    }

    loop {
        let command = match commands.recv() {
            Ok(command) => command,
            Err(_) => break,
        };
        match command {
            Command::Start => {
                if recording.swap(true, Ordering::Relaxed) {
                    continue;
                }
                let tx = seg_tx.clone();
                let partial = partial_tx.clone();
                let result = capture(CaptureArgs {
                    vad: &vad,
                    seg_tx: &tx,
                    partial_tx: &partial,
                    device: config.device.as_deref(),
                    recording: &recording,
                    emit: &emit,
                    strictness: config.strictness,
                    use_vad: config.use_vad,
                });
                recording.store(false, Ordering::Relaxed);
                if let Err(error) = result {
                    emit_event(&emit, Event::Error(format!("{error:#}")));
                }
                emit_event(&emit, Event::Stopped);
            }
            Command::Stop => {
                recording.store(false, Ordering::Relaxed);
            }
            Command::Exit => break,
        }
    }

    // Dropping the last senders lets the recognition thread finish.
    drop(seg_tx);
    drop(partial_tx);
    recording.store(false, Ordering::Relaxed);
}

fn load_engine(
    config: &SessionConfig,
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
        need_speaker: voiceprint.is_some(),
    })?;
    let version = engine.sherpa_version();
    let (parts, vad) = engine.into_parts();
    let vad = vad.context("microphone mode needs the VAD model")?;
    Ok((parts, vad, voiceprint, version))
}

struct CaptureArgs<'a> {
    vad: &'a Vad,
    seg_tx: &'a Sender<RecogMsg>,
    partial_tx: &'a Sender<Vec<f32>>,
    device: Option<&'a str>,
    recording: &'a AtomicBool,
    emit: &'a SharedEmit,
    strictness: GateThresholds,
    use_vad: bool,
}

fn capture(args: CaptureArgs<'_>) -> Result<()> {
    let CaptureArgs {
        vad,
        seg_tx,
        partial_tx,
        device,
        recording,
        emit,
        strictness,
        use_vad,
    } = args;

    // The device is re-enumerated on every capture, so plugging in a headset
    // takes effect on the next press without restarting the session.
    let host = cpal::default_host();
    let device = match device {
        Some(name) => host
            .input_devices()
            .context("cannot enumerate input devices")?
            .find(|device| {
                device
                    .name()
                    .map(|value| value.eq_ignore_ascii_case(name))
                    .unwrap_or(false)
            })
            .with_context(|| format!("no input device named {name}"))?,
        None => host
            .default_input_device()
            .context("no default input device")?,
    };

    let device_label = device.name().unwrap_or_else(|_| "<unknown>".to_string());
    let supported = device
        .default_input_config()
        .context("cannot read the default input configuration")?;
    let sample_format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let channels = config.channels as usize;
    let source_rate = config.sample_rate.0;

    let mic_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let (sender, receiver) = mpsc::channel::<Vec<f32>>();
    let error_sender = sender.clone();
    let error_flag = Arc::clone(&mic_error);

    let stream = match sample_format {
        cpal::SampleFormat::F32 => {
            build_stream::<f32>(&device, &config, channels, sender, error_sender, error_flag)?
        }
        cpal::SampleFormat::I16 => {
            build_stream::<i16>(&device, &config, channels, sender, error_sender, error_flag)?
        }
        cpal::SampleFormat::U16 => {
            build_stream::<u16>(&device, &config, channels, sender, error_sender, error_flag)?
        }
        other => bail!("unsupported input sample format {other:?}"),
    };

    stream.play().context("cannot start the microphone")?;

    emit_event(
        emit,
        Event::Status(format!("正在监听：{device_label}（{source_rate} Hz）")),
    );

    let mut resampler = StreamResampler::new(source_rate, TARGET_RATE);
    vad.reset();

    let mut partial_buffer = TrimBuffer::new(PARTIAL_WINDOW_SECONDS);
    let mut session_audio = TrimBuffer::new(VAD_BUFFER_SECONDS);
    let mut last_partial = Instant::now();
    let mut speaking = false;
    let mut last_segment_end: Option<usize> = None;
    // Whether any VAD segment of this capture reached the recognizer. The
    // whole-session fallback only runs when nothing was forwarded, so the
    // same audio can never be transcribed twice (the old check on the
    // worker's emitted count raced with queued segments and produced
    // duplicated text).
    let mut forwarded_any = false;

    while recording.load(Ordering::Relaxed) {
        let mic_failure = mic_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(message) = mic_failure {
            // The stream is dead (device unplugged, driver reset). End this
            // capture with the audio collected so far; the next press picks
            // the current default device again.
            emit_event(emit, Event::Error(format!("麦克风流错误：{message}")));
            break;
        }

        let raw = match receiver.recv_timeout(IDLE_TIMEOUT) {
            Ok(chunk) => chunk,
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => break,
        };

        let chunk = resampler.push(&raw);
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

        if speaking && last_partial.elapsed() >= PARTIAL_INTERVAL {
            last_partial = Instant::now();
            let snapshot = partial_buffer.as_slice().to_vec();
            // The recognizer drains this channel and keeps only the newest
            // snapshot, so previews never pile up or block audio consumption.
            let _ = partial_tx.send(snapshot);
        }
    }

    collect_tail(
        &receiver,
        &mut resampler,
        vad,
        &mut partial_buffer,
        &mut session_audio,
        use_vad,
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
    drop(stream);
    Ok(())
}

/// Keep reading the microphone briefly after release so the last syllable is
/// not cut off; silence ends the wait early, audio extends it a little.
fn collect_tail(
    receiver: &Receiver<Vec<f32>>,
    resampler: &mut StreamResampler,
    vad: &Vad,
    partial_buffer: &mut TrimBuffer,
    session_audio: &mut TrimBuffer,
    use_vad: bool,
) {
    let hard_deadline = Instant::now() + TAIL_HARD_LIMIT;
    let mut quiet_ms: u32 = 0;
    while Instant::now() < hard_deadline {
        let raw = match receiver.recv_timeout(TAIL_STEP) {
            Ok(raw) => raw,
            Err(_) => break, // the microphone stopped delivering data
        };
        let chunk = resampler.push(&raw);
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
            if let Ok(raw) = parts.transcribe_buffer(&buffer, TARGET_RATE) {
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

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    sender: mpsc::Sender<Vec<f32>>,
    error_sender: mpsc::Sender<Vec<f32>>,
    error_flag: Arc<Mutex<Option<String>>>,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let channels = channels.max(1);
    let stream = device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                let frames = data.len() / channels;
                let mut mixed = Vec::with_capacity(frames);
                for frame in 0..frames {
                    let base = frame * channels;
                    let mut sum = 0.0f32;
                    for channel in 0..channels {
                        sum += f32::from_sample(data[base + channel]);
                    }
                    // Guard against phase-aligned channels pushing the mix
                    // outside the [-1, 1] range.
                    mixed.push((sum / channels as f32).clamp(-1.0, 1.0));
                }
                let _ = sender.send(mixed);
            },
            move |error| {
                let _ = writeln!(std::io::stderr(), "microphone error: {error}");
                if let Ok(mut flag) = error_flag.lock() {
                    *flag = Some(error.to_string());
                }
                let _ = error_sender.send(Vec::new());
            },
            None,
        )
        .context("cannot open the microphone stream")?;
    Ok(stream)
}
