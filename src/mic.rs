use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::Sample;

use crate::abi::Vad;
use crate::audio::{StreamResampler, TARGET_RATE};
use crate::dictionary::Dictionary;
use crate::gate::{GateThresholds, Voiceprint};
use crate::models::Store;
use crate::pipeline::{default_threads, Engine, EngineOptions};

const PARTIAL_INTERVAL: Duration = Duration::from_millis(450);
const IDLE_TIMEOUT: Duration = Duration::from_millis(50);
const PARTIAL_WINDOW_SECONDS: f32 = 12.0;
const PREVIEW_WIDTH: usize = 96;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Ready,
    Status(String),
    Partial(String),
    Final(String),
    Error(String),
    Stopped,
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
    pub dictionary: Dictionary,
    pub models_dir: PathBuf,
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
            dictionary: Dictionary::default(),
            models_dir,
        }
    }
}

pub struct Session {
    commands: Sender<Command>,
    recording: Arc<AtomicBool>,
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
        let handle = std::thread::spawn(move || {
            let mut emit = emit;
            if let Err(error) = worker(config, receiver, flag, &mut emit) {
                emit(Event::Error(format!("{error:#}")));
            }
            emit(Event::Stopped);
        });
        let session = Self {
            commands,
            recording,
            handle: Some(handle),
        };
        if auto_start {
            session.press();
        }
        session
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

fn worker<F>(
    config: SessionConfig,
    commands: Receiver<Command>,
    recording: Arc<AtomicBool>,
    emit: &mut F,
) -> Result<()>
where
    F: FnMut(Event),
{
    emit(Event::Status("正在加载模型…".to_string()));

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
    emit(Event::Ready);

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
                let result = capture(
                    &engine,
                    config.device.as_deref(),
                    &recording,
                    emit,
                    voiceprint.as_ref(),
                    config.strictness,
                    &config.dictionary,
                );
                recording.store(false, Ordering::Relaxed);
                if let Err(error) = result {
                    emit(Event::Error(format!("{error:#}")));
                }
                emit(Event::Stopped);
            }
            Command::Stop => {
                recording.store(false, Ordering::Relaxed);
            }
            Command::Exit => break,
        }
    }

    recording.store(false, Ordering::Relaxed);
    Ok(())
}

pub fn run(engine: &Engine, device_name: Option<&str>) -> Result<()> {
    let recording = AtomicBool::new(true);
    let mut emit = |event: Event| match event {
        Event::Ready => {}
        Event::Status(message) => eprintln!("{message}"),
        Event::Partial(text) => print_partial(&text),
        Event::Final(text) => {
            eprint!("\r{}\r", " ".repeat(PREVIEW_WIDTH));
            println!("{text}");
        }
        Event::Error(message) => eprintln!("error: {message}"),
        Event::Stopped => {}
    };
    capture(
        engine,
        device_name,
        &recording,
        &mut emit,
        None,
        GateThresholds {
            threshold: 0.5,
            continue_threshold: 0.4,
        },
        &Dictionary::default(),
    )
}

#[allow(clippy::too_many_arguments)]
fn capture<F>(
    engine: &Engine,
    device_name: Option<&str>,
    recording: &AtomicBool,
    emit: &mut F,
    voiceprint: Option<&Voiceprint>,
    strictness: GateThresholds,
    dictionary: &Dictionary,
) -> Result<()>
where
    F: FnMut(Event),
{
    let host = cpal::default_host();
    let device = match device_name {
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

    let (sender, receiver) = mpsc::channel::<Vec<f32>>();
    let error_sender = sender.clone();

    let stream = match sample_format {
        cpal::SampleFormat::F32 => {
            build_stream::<f32>(&device, &config, channels, sender, error_sender)?
        }
        cpal::SampleFormat::I16 => {
            build_stream::<i16>(&device, &config, channels, sender, error_sender)?
        }
        cpal::SampleFormat::U16 => {
            build_stream::<u16>(&device, &config, channels, sender, error_sender)?
        }
        other => bail!("unsupported input sample format {other:?}"),
    };

    stream.play().context("cannot start the microphone")?;

    emit(Event::Status(format!(
        "正在监听：{device_label}（{source_rate} Hz）"
    )));

    let mut resampler = StreamResampler::new(source_rate, TARGET_RATE);
    let vad = engine
        .vad()
        .context("microphone mode needs the VAD model")?;
    vad.reset();

    let mut partial_buffer: Vec<f32> = Vec::new();
    let mut session_audio: Vec<f32> = Vec::new();
    let mut last_partial = Instant::now();
    let mut speaking = false;
    let mut printed_partial = false;

    let mut emitted = 0usize;

    while recording.load(Ordering::Relaxed) {
        let raw = match receiver.recv_timeout(IDLE_TIMEOUT) {
            Ok(chunk) => chunk,
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => break,
        };

        let chunk = resampler.push(&raw);
        if !chunk.is_empty() {
            let was_speaking = speaking;
            vad.accept(&chunk);
            speaking = vad.detected();

            session_audio.extend_from_slice(&chunk);
            if session_audio.len() > (TARGET_RATE as usize * 30) {
                let excess = session_audio.len() - TARGET_RATE as usize * 30;
                session_audio.drain(0..excess);
            }

            if speaking {
                if !was_speaking {
                    partial_buffer.clear();
                    last_partial = Instant::now();
                    printed_partial = false;
                }
                partial_buffer.extend_from_slice(&chunk);
                cap_window(&mut partial_buffer);
            }
        }

        if speaking && last_partial.elapsed() >= PARTIAL_INTERVAL {
            last_partial = Instant::now();
            if let Ok(text) = engine.transcribe_buffer(&partial_buffer, TARGET_RATE) {
                let text = dictionary.correct(&text);
                if !text.is_empty() {
                    emit(Event::Partial(text));
                    printed_partial = true;
                }
            }
        }

        emitted += drain_segments(
            engine,
            vad,
            voiceprint,
            strictness,
            dictionary,
            emit,
            &mut printed_partial,
            &mut partial_buffer,
            &mut speaking,
        )?;
    }

    for _ in 0..4 {
        match receiver.recv_timeout(Duration::from_millis(80)) {
            Ok(raw) => {
                let chunk = resampler.push(&raw);
                if !chunk.is_empty() {
                    vad.accept(&chunk);
                    partial_buffer.extend_from_slice(&chunk);
                    session_audio.extend_from_slice(&chunk);
                    cap_window(&mut partial_buffer);
                }
            }
            Err(_) => break,
        }
    }

    vad.flush();
    emitted += drain_segments(
        engine,
        vad,
        voiceprint,
        strictness,
        dictionary,
        emit,
        &mut printed_partial,
        &mut partial_buffer,
        &mut speaking,
    )?;

    if emitted == 0 {
        let audio = if session_audio.len() >= (TARGET_RATE as usize * 2 / 5) {
            session_audio.clone()
        } else {
            partial_buffer.clone()
        };
        if audio.len() >= (TARGET_RATE as usize / 4)
            && gate_allows(engine, voiceprint, strictness, &audio)
        {
            let text = dictionary.correct(&engine.transcribe_buffer(&audio, TARGET_RATE)?);
            if printed_partial {
                emit(Event::Partial(String::new()));
            }
            if !text.is_empty() {
                emit(Event::Final(text));
            }
        } else {
            emit(Event::Status("声纹不匹配，已忽略这段".to_string()));
        }
    }

    vad.reset();
    drop(stream);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn drain_segments<F>(
    engine: &Engine,
    vad: &Vad,
    voiceprint: Option<&Voiceprint>,
    strictness: GateThresholds,
    dictionary: &Dictionary,
    emit: &mut F,
    printed_partial: &mut bool,
    partial_buffer: &mut Vec<f32>,
    speaking: &mut bool,
) -> Result<usize>
where
    F: FnMut(Event),
{
    let mut emitted = 0usize;

    while !vad.is_empty() {
        let Some(segment) = vad.front() else {
            break;
        };
        vad.pop();

        if segment.samples.len() < (TARGET_RATE as usize / 4) {
            continue;
        }

        if !gate_allows(engine, voiceprint, strictness, &segment.samples) {
            emit(Event::Status("声纹不匹配，已忽略这段".to_string()));
            partial_buffer.clear();
            *speaking = false;
            continue;
        }

        let text = dictionary.correct(&engine.transcribe_buffer(&segment.samples, TARGET_RATE)?);

        if *printed_partial {
            emit(Event::Partial(String::new()));
            *printed_partial = false;
        }
        if !text.is_empty() {
            emit(Event::Final(text));
            emitted += 1;
        }
        partial_buffer.clear();
        *speaking = false;
    }

    Ok(emitted)
}

fn gate_allows(
    engine: &Engine,
    voiceprint: Option<&Voiceprint>,
    strictness: GateThresholds,
    samples: &[f32],
) -> bool {
    let Some(print) = voiceprint else {
        return true;
    };
    let Some(extractor) = engine.extractor() else {
        return true;
    };
    match extractor.embed(samples) {
        Some(embedding) => print.score(&embedding) >= strictness.threshold,
        None => false,
    }
}

fn cap_window(buffer: &mut Vec<f32>) {
    let limit = (PARTIAL_WINDOW_SECONDS * TARGET_RATE as f32) as usize;
    if buffer.len() > limit {
        let excess = buffer.len() - limit;
        buffer.drain(0..excess);
    }
}

fn print_partial(text: &str) {
    let tail: String = {
        let count = text.chars().count();
        if count <= PREVIEW_WIDTH {
            text.to_string()
        } else {
            text.chars().skip(count - PREVIEW_WIDTH).collect()
        }
    };
    let padding = PREVIEW_WIDTH.saturating_sub(tail.chars().count());
    eprint!("\r{}{}", tail, " ".repeat(padding));
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    sender: mpsc::Sender<Vec<f32>>,
    error_sender: mpsc::Sender<Vec<f32>>,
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
                    mixed.push(sum / channels as f32);
                }
                let _ = sender.send(mixed);
            },
            move |error| {
                let _ = writeln!(std::io::stderr(), "microphone error: {error}");
                let _ = error_sender.send(Vec::new());
            },
            None,
        )
        .context("cannot open the microphone stream")?;
    Ok(stream)
}
