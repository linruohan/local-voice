use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::Sample;

use crate::audio::{StreamResampler, TARGET_RATE};
use crate::pipeline::Engine;

const PARTIAL_INTERVAL: Duration = Duration::from_millis(450);
const IDLE_TIMEOUT: Duration = Duration::from_millis(50);
const PARTIAL_WINDOW_SECONDS: f32 = 12.0;
const PREVIEW_WIDTH: usize = 96;

pub fn run(engine: &Engine, device_name: Option<&str>) -> Result<()> {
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

    eprintln!(
        "listening on {device_label} ({} Hz, {} channel(s)) - Ctrl+C to stop",
        source_rate, channels
    );

    let mut resampler = StreamResampler::new(source_rate, TARGET_RATE);
    let vad = engine
        .vad()
        .context("microphone mode needs the VAD model")?;
    vad.reset();

    let mut partial_buffer: Vec<f32> = Vec::new();
    let mut last_partial = Instant::now();
    let mut speaking = false;
    let printed_partial = std::cell::Cell::new(false);

    loop {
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
                    eprintln!("[speech]");
                    partial_buffer.clear();
                    last_partial = Instant::now();
                }
                partial_buffer.extend_from_slice(&chunk);
                cap_window(&mut partial_buffer);
            }
        }

        if speaking && last_partial.elapsed() >= PARTIAL_INTERVAL {
            last_partial = Instant::now();
            if let Ok(text) = engine.transcribe_buffer(&partial_buffer, TARGET_RATE) {
                if !text.is_empty() {
                    print_partial(&text);
                    printed_partial.set(true);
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

            let text = engine.transcribe_buffer(&segment.samples, TARGET_RATE)?;
            if printed_partial.get() {
                eprint!("\r{}\r", " ".repeat(PREVIEW_WIDTH));
                printed_partial.set(false);
            }
            if !text.is_empty() {
                println!("{text}");
            }
            partial_buffer.clear();
            speaking = false;
        }
    }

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
