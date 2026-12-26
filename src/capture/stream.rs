use std::sync::Arc;

use anyhow::{Context, Result};
use cpal::traits::DeviceTrait;
use cpal::Sample;

use super::SharedInput;

pub(in crate::capture) fn build_stream<T>(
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
