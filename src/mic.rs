use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::Sample;

use crate::audio::{StreamResampler, TARGET_RATE};
use crate::gate::{GateThresholds, Voiceprint};
use crate::models::Store;
use crate::pipeline::{default_threads, Engine, EngineOptions};

const PARTIAL_INTERVAL: Duration = Duration::from_millis(450);
const IDLE_TIMEOUT: Duration = Duration::from_millis(50);
const PARTIAL_WINDOW_SECONDS: f32 = 12.0;
const PREVIEW_WIDTH: usize = 96;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Status(String),
    Partial(String),
    Final(String),
    Error(String),
    Stopped,
}

pub struct SessionConfig {
    pub home: PathBuf,
    pub lib_dir: Option<PathBuf>,
    pub device: Option<String>,
    pub language: Option<String>,
    pub threads: i32,
    pub voiceprint: Option<PathBuf>,
    pub strictness: GateThresholds,
}

impl SessionConfig {
    pub fn new(home: PathBuf) -> Self {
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
        }
    }
}

pub struct Session {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Session {
    pub fn start<F>(config: SessionConfig, emit: F) -> Session
    where
        F: Fn(Event) + Send + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            let mut emit = emit;
            if let Err(error) = run_worker(&config, &flag, &mut emit) {
                emit(Event::Error(format!("{error:#}")));
            }
            emit(Event::Stopped);
        });
        Self {
            stop,
            handle: Some(handle),
        }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    pub fn is_finished(&self) -> bool {
        self.handle
            .as_ref()
            .map(|handle| handle.is_finished())
            .unwrap_or(true)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn run_worker<F>(config: &SessionConfig, stop: &AtomicBool, emit: &mut F) -> Result<()>
where
    F: FnMut(Event),
{
    emit(Event::Status("正在加载模型…".to_string()));

    let store = Store::new(config.home.join("models"));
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

    let voiceprint2 = voiceprint.clone();
    capture(
        &engine,
        config.device.as_deref(),
        stop,
        emit,
        voiceprint2.as_ref(),
        config.strictness,
    )
}

pub fn run(engine: &Engine, device_name: Option<&str>) -> Result<()> {
    let stop = AtomicBool::new(false);
    let mut emit = |event: Event| match event {
        Event::Status(message) => eprintln!("{message}"),
        Event::Partial(text) => print_partial(&text),
        Event::Final(text) => {
            eprint!("\r{}\r", " ".repeat(PREVIEW_WIDTH));
            println!("{text}");
        }
        Event::Error(message) => eprintln!("error: {message}"),
        Event::Stopped => {}
    };
    capture(engine, device_name, &stop, &mut emit, None, GateThresholds {
        threshold: 0.5,
        continue_threshold: 0.4,
    })
}

fn capture<F>(
    engine: &Engine,
    device_name: Option<&str>,
    stop: &AtomicBool,
    emit: &mut F,
    voiceprint: Option<&Voiceprint>,
    strictness: GateThresholds,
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
        cpal::SampleFormat::F32 => build_stream::<f32>(&device, &config, channels, sender, error_sender)?,
        cpal::SampleFormat::I16 => build_stream::<i16>(&device, &config, channels, sender, error_sender)?,
        cpal::SampleFormat::U16 => build_stream::<u16>(&device, &config, channels, sender, error_sender)?,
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
    let mut last_partial = Instant::now();
    let mut speaking = false;
    let mut printed_partial = false;

    loop {
        if stop.load(Ordering::Relaxed) {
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
            vad.accept(&chunk);
            speaking = vad.detected();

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
                if !text.is_empty() {
                    emit(Event::Partial(text));
                    printed_partial = true;
                }
            }
        }

        while !vad.is_empty() {
            let Some(segment) = vad.front() else {
                break;
            };
            vad.pop();

            if segment.samples.len() < (TARGET_RATE as usize / 4) {
                continue;
            }

            let mut chunk_text = String::new();
            let mut gate_rejected = false;
            if let Some(print) = voiceprint {
                if let Some(extractor) = engine.extractor() {
                    match extractor.embed(&segment.samples) {
                        Some(embedding) => {
                            if print.score(&embedding) < strictness.threshold {
                                gate_rejected = true;
                            }
                        }
                        None => gate_rejected = true,
                    }
                }
            }

            if gate_rejected {
                emit(Event::Status("声纹不匹配，已忽略这段".to_string()));
            } else {
                chunk_text = engine.transcribe_buffer(&segment.samples, TARGET_RATE)?;
            }

            if printed_partial {
                emit(Event::Partial(String::new()));
                printed_partial = false;
            }
            if !chunk_text.is_empty() {
                emit(Event::Final(chunk_text));
            }
            partial_buffer.clear();
            speaking = false;
        }
    }

    drop(stream);
    Ok(())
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
                eprintln!("microphone error: {error}");
                let _ = error_sender.send(Vec::new());
            },
            None,
        )
        .context("cannot open the microphone stream")?;
    Ok(stream)
}

pub fn drain(rx: &Receiver<Event>, out: &mut Vec<Event>) {
    while let Ok(event) = rx.try_recv() {
        out.push(event);
    }
}
