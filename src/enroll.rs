use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::Sample;

use crate::abi::{Sherpa, SpeakerExtractor, Vad};
use crate::audio::{StreamResampler, TARGET_RATE};
use crate::gate::{self, Voiceprint};
use crate::models::{Role, Store};
use crate::pipeline::{
    VAD_BUFFER_SECONDS, VAD_MAX_SPEECH, VAD_MIN_SILENCE, VAD_MIN_SPEECH, VAD_THRESHOLD,
    VAD_WINDOW_SIZE,
};

pub const MAX_CLIP_SECONDS: f32 = 30.0;

pub fn input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let mut names = Vec::new();
    if let Ok(devices) = host.input_devices() {
        for device in devices {
            if let Ok(name) = device.name() {
                if !name.trim().is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    names
}

pub struct Recorder {
    stop: Arc<AtomicBool>,
    samples: Arc<AtomicUsize>,
    handle: Option<JoinHandle<Result<Vec<f32>>>>,
    device: String,
}

impl Recorder {
    pub fn start(device: Option<&str>, max_seconds: f32) -> Result<Self> {
        let host = cpal::default_host();
        let input = match device {
            Some(name) if !name.trim().is_empty() => host
                .input_devices()
                .context("cannot enumerate input devices")?
                .find(|device| {
                    device
                        .name()
                        .map(|value| value.eq_ignore_ascii_case(name))
                        .unwrap_or(false)
                })
                .with_context(|| format!("no input device named {name}"))?,
            _ => host
                .default_input_device()
                .context("no default input device")?,
        };
        let device_name = input.name().unwrap_or_else(|_| "default".to_string());

        let stop = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(AtomicUsize::new(0));
        let flag = Arc::clone(&stop);
        let counter = Arc::clone(&samples);
        let limit = (max_seconds.max(1.0) * TARGET_RATE as f32) as usize;

        let handle = std::thread::spawn(move || capture(&input, &flag, &counter, limit));

        Ok(Self {
            stop,
            samples,
            handle: Some(handle),
            device: device_name,
        })
    }

    pub fn device(&self) -> &str {
        &self.device
    }

    pub fn recorded_seconds(&self) -> f32 {
        self.samples.load(Ordering::Relaxed) as f32 / TARGET_RATE as f32
    }

    pub fn is_finished(&self) -> bool {
        self.handle
            .as_ref()
            .map(|handle| handle.is_finished())
            .unwrap_or(true)
    }

    pub fn stop(&mut self) -> Result<Vec<f32>> {
        self.stop.store(true, Ordering::Relaxed);
        match self.handle.take() {
            Some(handle) => handle
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("recording thread panicked"))),
            None => Ok(Vec::new()),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn capture(
    device: &cpal::Device,
    stop: &AtomicBool,
    counter: &AtomicUsize,
    limit: usize,
) -> Result<Vec<f32>> {
    let supported = device
        .default_input_config()
        .context("cannot read the default input configuration")?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let channels = config.channels as usize;
    let source_rate = config.sample_rate.0;

    let (sender, receiver) = mpsc::channel::<Vec<f32>>();
    let errors = sender.clone();

    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(device, &config, channels, sender, errors)?,
        cpal::SampleFormat::I16 => build::<i16>(device, &config, channels, sender, errors)?,
        cpal::SampleFormat::U16 => build::<u16>(device, &config, channels, sender, errors)?,
        other => bail!("unsupported input sample format {other:?}"),
    };
    stream.play().context("cannot start the microphone")?;

    let mut resampler = StreamResampler::new(source_rate, TARGET_RATE);
    let mut out: Vec<f32> = Vec::with_capacity(limit);
    let started = Instant::now();

    while !stop.load(Ordering::Relaxed) && out.len() < limit {
        if started.elapsed() > Duration::from_secs(MAX_CLIP_SECONDS as u64 + 5) {
            break;
        }
        let raw = match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(chunk) => chunk,
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let chunk = resampler.push(&raw);
        if chunk.is_empty() {
            continue;
        }
        let remaining = limit.saturating_sub(out.len());
        let take = remaining.min(chunk.len());
        out.extend_from_slice(&chunk[..take]);
        counter.store(out.len(), Ordering::Relaxed);
    }

    drop(stream);
    Ok(out)
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    sender: mpsc::Sender<Vec<f32>>,
    errors: mpsc::Sender<Vec<f32>>,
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
                let _ = errors.send(Vec::new());
            },
            None,
        )
        .context("cannot open the microphone stream")?;
    Ok(stream)
}

pub struct Enrolled {
    pub voiceprint: Voiceprint,
    pub speech_seconds: Vec<f32>,
}

pub fn build_voiceprint(
    store: &Store,
    lib_dir: Option<&Path>,
    clips: &[Vec<f32>],
) -> Result<Enrolled> {
    let lib = crate::abi::resolve_lib_dir(lib_dir)?;
    let sherpa = Arc::new(Sherpa::load(&lib)?);
    let vad_model = store.require(Role::Vad)?;
    let speaker_model = store.require(Role::Speaker)?;

    let vad = Vad::new(
        &sherpa,
        &vad_model,
        VAD_THRESHOLD,
        VAD_MIN_SILENCE,
        VAD_MIN_SPEECH,
        VAD_MAX_SPEECH,
        VAD_WINDOW_SIZE,
        VAD_BUFFER_SECONDS,
    )?;
    let extractor = SpeakerExtractor::new(&sherpa, &speaker_model)?;

    let mut speech_clips = Vec::new();
    let mut speech_seconds = Vec::new();

    for (index, clip) in clips.iter().enumerate() {
        if clip.is_empty() {
            bail!("第 {} 段是空的", index + 1);
        }
        vad.reset();
        let speech = gate::extract_speech(&vad, clip);
        let joined: Vec<f32> = speech.into_iter().flatten().collect();
        let seconds = joined.len() as f32 / TARGET_RATE as f32;
        if seconds <= 0.0 {
            bail!("第 {} 段没有检测到语音", index + 1);
        }
        speech_seconds.push(seconds);
        speech_clips.push(joined);
    }

    let voiceprint = gate::build_enrollment(&extractor, &speech_clips, TARGET_RATE)?;
    Ok(Enrolled {
        voiceprint,
        speech_seconds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_clip_seconds_is_sane() {
        assert!(MAX_CLIP_SECONDS >= 10.0);
    }

    #[test]
    fn devices_list_does_not_panic() {
        let _ = input_devices();
    }
}
