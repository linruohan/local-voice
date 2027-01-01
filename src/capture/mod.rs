mod ring;

use std::cell::UnsafeCell;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, Thread};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Cap the pending microphone queue so a stalled consumer cannot grow without
/// bound. 8 seconds of 48 kHz audio already spans many capture poll intervals.
const MAX_QUEUE_SECONDS: f32 = 8.0;

/// WASAPI enumeration and stream setup are not safe to run from several
/// threads at once. UI tests construct many apps together, and a refresh can
/// overlap a capture open, so every host lookup takes this lock.
static AUDIO_HOST: Mutex<()> = Mutex::new(());

pub(crate) fn lock_audio_host() -> MutexGuard<'static, ()> {
    AUDIO_HOST
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

use ring::SpscRing;

pub(in crate::capture) struct SharedInput {
    pub(in crate::capture) ring: SpscRing,
    /// Mix buffer owned exclusively by the audio callback thread.
    pub(in crate::capture) mix: UnsafeCell<Vec<f32>>,
    pub(in crate::capture) error: Mutex<Option<String>>,
    /// Sticky: `take_error` consumes the message, but the stream stays dead.
    pub(in crate::capture) failed: std::sync::atomic::AtomicBool,
    pub(in crate::capture) consumer: Thread,
}

unsafe impl Send for SharedInput {}
unsafe impl Sync for SharedInput {}

const MIX_CAPACITY: usize = 4_096;

/// Live microphone input. The audio callback mixes to mono and writes into a
/// preallocated ring; the consumer drains that ring. The callback never waits
/// on a lock held by the capture thread.
pub struct MicInput {
    _stream: cpal::Stream,
    shared: Arc<SharedInput>,
    /// Samples the consumer already popped but then handed back, so a newer
    /// capture can read them before the ring.
    unread: Mutex<Vec<f32>>,
    has_unread: std::sync::atomic::AtomicBool,
    pub sample_rate: u32,
    pub label: String,
}

impl MicInput {
    pub fn open(device_name: Option<&str>) -> Result<Self> {
        let _host_guard = lock_audio_host();
        let host = cpal::default_host();
        let device = match device_name {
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

        let label = device.name().unwrap_or_else(|_| "<unknown>".to_string());
        let supported = device
            .default_input_config()
            .context("cannot read the default input configuration")?;
        let sample_format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let channels = (config.channels as usize).max(1);
        let sample_rate = config.sample_rate.0;
        let limit = ((sample_rate as f32) * MAX_QUEUE_SECONDS) as usize;

        let shared = Arc::new(SharedInput {
            ring: SpscRing::with_capacity(limit.max(sample_rate as usize)),
            mix: UnsafeCell::new(Vec::with_capacity(MIX_CAPACITY)),
            error: Mutex::new(None),
            failed: std::sync::atomic::AtomicBool::new(false),
            consumer: thread::current(),
        });

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                build_stream::<f32>(&device, &config, channels, Arc::clone(&shared))?
            }
            cpal::SampleFormat::I16 => {
                build_stream::<i16>(&device, &config, channels, Arc::clone(&shared))?
            }
            cpal::SampleFormat::U16 => {
                build_stream::<u16>(&device, &config, channels, Arc::clone(&shared))?
            }
            other => bail!("unsupported input sample format {other:?}"),
        };
        stream.play().context("cannot start the microphone")?;

        Ok(Self {
            _stream: stream,
            shared,
            unread: Mutex::new(Vec::new()),
            has_unread: std::sync::atomic::AtomicBool::new(false),
            sample_rate,
            label,
        })
    }

    /// Wait up to `timeout` for samples, then drain whatever is queued.
    pub fn wait_drain(&self, timeout: Duration) -> Vec<f32> {
        let mut out = Vec::new();
        self.wait_drain_into(timeout, &mut out);
        out
    }

    /// Same as [`wait_drain`], but reuse `out` so the capture loop does not
    /// allocate a fresh buffer on every 50 ms poll.
    pub fn wait_drain_into(&self, timeout: Duration, out: &mut Vec<f32>) {
        out.clear();
        self.take_unread_into(out);
        self.shared.ring.pop_into(out);
        if out.is_empty() && !self.has_error() {
            thread::park_timeout(timeout);
            self.shared.ring.pop_into(out);
        }
    }

    /// Drain whatever is already queued, without waiting for more samples.
    pub fn drain_into(&self, out: &mut Vec<f32>) {
        out.clear();
        self.take_unread_into(out);
        self.shared.ring.pop_into(out);
    }

    /// Return samples that were popped for a capture that no longer owns them.
    pub fn unread(&self, samples: &mut Vec<f32>) {
        if samples.is_empty() {
            return;
        }
        let mut slot = self
            .unread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_empty() {
            std::mem::swap(&mut *slot, samples);
            self.has_unread
                .store(true, std::sync::atomic::Ordering::Release);
            return;
        }
        let mut combined = std::mem::take(samples);
        combined.append(&mut slot);
        *slot = combined;
        self.has_unread
            .store(true, std::sync::atomic::Ordering::Release);
    }

    fn take_unread_into(&self, out: &mut Vec<f32>) {
        if !self.has_unread.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        let mut slot = self
            .unread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !slot.is_empty() {
            out.append(&mut slot);
        }
        self.has_unread
            .store(false, std::sync::atomic::Ordering::Release);
    }

    pub fn take_error(&self) -> Option<String> {
        if !self.has_error() {
            return None;
        }
        self.shared
            .error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }

    /// Samples discarded because the consumer fell behind the 32-second ring.
    pub fn take_dropped(&self) -> usize {
        self.shared.ring.take_dropped()
    }

    pub fn has_error(&self) -> bool {
        self.shared
            .failed
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

mod stream;
use stream::build_stream;

#[cfg(test)]
mod tests;
