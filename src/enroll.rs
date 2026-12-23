use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use cpal::traits::{DeviceTrait, HostTrait};

use crate::abi::{Sherpa, SpeakerExtractor, Vad};
use crate::audio::{StreamResampler, TARGET_RATE};
use crate::capture::MicInput;
use crate::gate::{self, Voiceprint};
use crate::models::{Role, Store};
use crate::pipeline::VAD_PARAMS;

pub const MAX_CLIP_SECONDS: f32 = 30.0;

pub fn input_devices() -> Vec<String> {
    let _host_guard = crate::capture::lock_audio_host();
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
        let device_name = device
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("")
            .to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(AtomicUsize::new(0));
        let flag = Arc::clone(&stop);
        let counter = Arc::clone(&samples);
        let limit = (max_seconds.max(1.0) * TARGET_RATE as f32) as usize;
        let capture_device = device_name.clone();

        let (ready_tx, ready_rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let selected = if capture_device.is_empty() {
                None
            } else {
                Some(capture_device.as_str())
            };
            match MicInput::open(selected) {
                Ok(mic) => {
                    let _ = ready_tx.send(Ok(mic.label.clone()));
                    capture_from(mic, &flag, &counter, limit)
                }
                Err(error) => {
                    let message = format!("{error:#}");
                    let _ = ready_tx.send(Err(message.clone()));
                    Err(anyhow::anyhow!(message))
                }
            }
        });

        let opened = ready_rx
            .recv()
            .unwrap_or_else(|_| Err("recording thread exited".to_string()));
        let label = match opened {
            Ok(label) => label,
            Err(error) => {
                let _ = handle.join();
                bail!("{error}");
            }
        };

        Ok(Self {
            stop,
            samples,
            handle: Some(handle),
            device: label,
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

fn capture_from(
    mic: MicInput,
    stop: &AtomicBool,
    counter: &AtomicUsize,
    limit: usize,
) -> Result<Vec<f32>> {
    let mut resampler = StreamResampler::new(mic.sample_rate, TARGET_RATE);
    let mut out: Vec<f32> = Vec::with_capacity(limit);
    let mut raw = Vec::new();
    let mut chunk = Vec::new();
    let started = Instant::now();

    while !stop.load(Ordering::Relaxed) && out.len() < limit {
        if started.elapsed() > Duration::from_secs(MAX_CLIP_SECONDS as u64 + 5) {
            break;
        }
        if let Some(error) = mic.take_error() {
            bail!("microphone error: {error}");
        }
        let dropped = mic.take_dropped();
        if dropped > 0 {
            bail!("麦克风缓冲已满，丢掉了 {dropped} 个采样，请重新朗读这一段");
        }
        mic.wait_drain_into(Duration::from_millis(50), &mut raw);
        resampler.push_into(&raw, &mut chunk);
        if chunk.is_empty() {
            continue;
        }
        let remaining = limit.saturating_sub(out.len());
        let take = remaining.min(chunk.len());
        out.extend_from_slice(&chunk[..take]);
        counter.store(out.len(), Ordering::Relaxed);
    }

    let dropped = mic.take_dropped();
    if dropped > 0 {
        bail!("麦克风缓冲已满，丢掉了 {dropped} 个采样，请重新朗读这一段");
    }
    mic.drain_into(&mut raw);
    resampler.push_into(&raw, &mut chunk);
    if !chunk.is_empty() && out.len() < limit {
        let remaining = limit.saturating_sub(out.len());
        let take = remaining.min(chunk.len());
        out.extend_from_slice(&chunk[..take]);
        counter.store(out.len(), Ordering::Relaxed);
    }
    if out.len() < limit {
        resampler.flush_into(&mut chunk);
        if !chunk.is_empty() {
            let remaining = limit.saturating_sub(out.len());
            let take = remaining.min(chunk.len());
            out.extend_from_slice(&chunk[..take]);
            counter.store(out.len(), Ordering::Relaxed);
        }
    }
    let dropped = mic.take_dropped();
    if dropped > 0 {
        bail!("麦克风缓冲已满，丢掉了 {dropped} 个采样，请重新朗读这一段");
    }

    Ok(out)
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
    let sherpa = Sherpa::shared(&lib)?;
    let vad_model = store.require(Role::Vad)?;
    let speaker_model = store.require(Role::Speaker)?;

    let vad = Vad::new(&sherpa, &vad_model, VAD_PARAMS)?;
    let extractor = SpeakerExtractor::new(&sherpa, &speaker_model)?;

    let mut speech_clips = Vec::new();
    let mut speech_seconds = Vec::new();

    for (index, clip) in clips.iter().enumerate() {
        if clip.is_empty() {
            bail!("第 {} 段是空的", index + 1);
        }
        vad.reset();
        let joined = gate::join_speech(gate::extract_speech(&vad, clip));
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
        const { assert!(MAX_CLIP_SECONDS >= 10.0) };
    }

    #[test]
    fn devices_list_does_not_panic() {
        let _ = input_devices();
    }

    #[test]
    fn devices_list_is_safe_from_several_threads() {
        let handles: Vec<_> = (0..8).map(|_| std::thread::spawn(input_devices)).collect();
        for handle in handles {
            let _ = handle.join().expect("device enumeration thread");
        }
    }
}
