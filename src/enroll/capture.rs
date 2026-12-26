use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::{bail, Result};

use crate::audio::{StreamResampler, TARGET_RATE};
use crate::capture::MicInput;

use super::MAX_CLIP_SECONDS;

pub(super) fn capture_from(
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
