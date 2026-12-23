use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, Thread};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::Sample;

/// Cap the pending microphone queue so a stalled consumer cannot grow without
/// bound. 32 seconds of 48 kHz audio is far more than one hold-to-talk turn.
const MAX_QUEUE_SECONDS: f32 = 32.0;

/// WASAPI enumeration and stream setup are not safe to run from several
/// threads at once. UI tests construct many apps together, and a refresh can
/// overlap a capture open, so every host lookup takes this lock.
static AUDIO_HOST: Mutex<()> = Mutex::new(());

pub(crate) fn lock_audio_host() -> MutexGuard<'static, ()> {
    AUDIO_HOST
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Single-producer / single-consumer ring. The audio callback is the only
/// writer and the capture thread is the only reader, so neither side needs a
/// mutex on the hot path.
struct SpscRing {
    buf: Box<[UnsafeCell<f32>]>,
    mask: usize,
    write: AtomicUsize,
    read: AtomicUsize,
    dropped: AtomicUsize,
}

unsafe impl Send for SpscRing {}
unsafe impl Sync for SpscRing {}

impl SpscRing {
    fn with_capacity(min_capacity: usize) -> Self {
        let capacity = min_capacity.max(2).next_power_of_two();
        let mut buf = Vec::with_capacity(capacity);
        buf.resize_with(capacity, || UnsafeCell::new(0.0));
        Self {
            buf: buf.into_boxed_slice(),
            mask: capacity - 1,
            write: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
            dropped: AtomicUsize::new(0),
        }
    }

    fn push_slice(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let mut write = self.write.load(Ordering::Relaxed);
        let read = self.read.load(Ordering::Acquire);
        let capacity = self.mask + 1;
        let free = capacity.saturating_sub(write.wrapping_sub(read));
        let take = samples.len().min(free);
        let dropped = samples.len() - take;
        let mut remaining = &samples[..take];
        while !remaining.is_empty() {
            let index = write & self.mask;
            let contiguous = (capacity - index).min(remaining.len());
            unsafe {
                std::ptr::copy_nonoverlapping(
                    remaining.as_ptr(),
                    self.buf[index].get(),
                    contiguous,
                );
            }
            write = write.wrapping_add(contiguous);
            remaining = &remaining[contiguous..];
        }
        self.write.store(write, Ordering::Release);
        if dropped > 0 {
            self.dropped.fetch_add(dropped, Ordering::Relaxed);
        }
    }

    fn pop_into(&self, out: &mut Vec<f32>) {
        let mut read = self.read.load(Ordering::Relaxed);
        let write = self.write.load(Ordering::Acquire);
        let available = write.wrapping_sub(read);
        if available == 0 {
            return;
        }
        let capacity = self.mask + 1;
        out.reserve(available);
        let mut left = available;
        while left > 0 {
            let index = read & self.mask;
            let contiguous = (capacity - index).min(left);
            let start = out.len();
            out.resize(start + contiguous, 0.0);
            unsafe {
                std::ptr::copy_nonoverlapping(
                    self.buf[index].get(),
                    out[start..].as_mut_ptr(),
                    contiguous,
                );
            }
            read = read.wrapping_add(contiguous);
            left -= contiguous;
        }
        self.read.store(read, Ordering::Release);
    }

    fn take_dropped(&self) -> usize {
        self.dropped.swap(0, Ordering::Relaxed)
    }
}

struct SharedInput {
    ring: SpscRing,
    /// Mix buffer owned exclusively by the audio callback thread.
    mix: UnsafeCell<Vec<f32>>,
    error: Mutex<Option<String>>,
    /// Sticky: `take_error` consumes the message, but the stream stays dead.
    failed: std::sync::atomic::AtomicBool,
    consumer: Thread,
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
            return;
        }
        let mut combined = std::mem::take(samples);
        combined.append(&mut slot);
        *slot = combined;
    }

    fn take_unread_into(&self, out: &mut Vec<f32>) {
        let mut slot = self
            .unread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !slot.is_empty() {
            out.append(&mut slot);
        }
    }

    pub fn take_error(&self) -> Option<String> {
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

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    shared: Arc<SharedInput>,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let callback_shared = Arc::clone(&shared);
    let error_shared = shared;
    let stream = device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                let frames = data.len() / channels;
                let mixed = unsafe { &mut *callback_shared.mix.get() };
                let mut offset = 0usize;
                while offset < frames {
                    mixed.clear();
                    let take = (frames - offset).min(mixed.capacity().max(1));
                    if channels == 1 {
                        for frame in 0..take {
                            mixed.push(f32::from_sample(data[offset + frame]).clamp(-1.0, 1.0));
                        }
                    } else {
                        for frame in 0..take {
                            let base = (offset + frame) * channels;
                            let mut sum = 0.0f32;
                            for channel in 0..channels {
                                sum += f32::from_sample(data[base + channel]);
                            }
                            mixed.push((sum / channels as f32).clamp(-1.0, 1.0));
                        }
                    }
                    callback_shared.ring.push_slice(mixed);
                    offset += take;
                }
                callback_shared.consumer.unpark();
            },
            move |error| {
                error_shared
                    .failed
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                let mut slot = error_shared
                    .error
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *slot = Some(error.to_string());
                drop(slot);
                error_shared.consumer.unpark();
            },
            None,
        )
        .context("cannot open the microphone stream")?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_roundtrip_and_drops_when_full() {
        let ring = SpscRing::with_capacity(4);
        ring.push_slice(&[1.0, 2.0, 3.0]);
        let mut out = Vec::new();
        ring.pop_into(&mut out);
        assert_eq!(out, vec![1.0, 2.0, 3.0]);
        out.clear();
        ring.pop_into(&mut out);
        assert!(out.is_empty());

        ring.push_slice(&[4.0, 5.0, 6.0, 7.0, 8.0]);
        out.clear();
        ring.pop_into(&mut out);
        assert_eq!(out, vec![4.0, 5.0, 6.0, 7.0]);
        assert_eq!(ring.take_dropped(), 1);
        assert_eq!(ring.take_dropped(), 0);

        ring.push_slice(&[9.0, 10.0, 11.0]);
        out.clear();
        ring.pop_into(&mut out);
        assert_eq!(out, vec![9.0, 10.0, 11.0]);
    }
}
