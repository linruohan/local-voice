use anyhow::{bail, Result};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::audio::TARGET_RATE;
use crate::capture::MicInput;

use super::capture::capture_from;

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
