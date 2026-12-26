use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::{bail, Context, Result};

pub const TARGET_RATE: u32 = 16_000;

pub struct Clip {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

impl Clip {
    pub fn duration_seconds(&self) -> f32 {
        if self.sample_rate == 0 {
            return 0.0;
        }
        self.samples.len() as f32 / self.sample_rate as f32
    }
}

pub fn read_wav(path: &Path) -> Result<Clip> {
    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let mut reader = hound::WavReader::new(BufReader::new(file))
        .with_context(|| format!("{} is not a readable WAV file", path.display()))?;

    let spec = reader.spec();
    if spec.channels == 0 {
        bail!("{} has no audio channels", path.display());
    }

    let channels = spec.channels as usize;
    let frames = reader.duration() as usize;
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => decode_mono(reader.samples::<f32>(), channels, frames)
            .with_context(|| format!("cannot decode float samples in {}", path.display()))?,
        hound::SampleFormat::Int => {
            let bits = spec.bits_per_sample.clamp(1, 32);
            let scale = (1u64 << (bits - 1)) as f32;
            decode_mono(
                reader
                    .samples::<i32>()
                    .map(|value| value.map(|sample| sample as f32 / scale)),
                channels,
                frames,
            )
            .with_context(|| format!("cannot decode integer samples in {}", path.display()))?
        }
    };

    Ok(Clip {
        samples,
        sample_rate: spec.sample_rate,
    })
}

fn decode_mono<I>(samples: I, channels: usize, frames: usize) -> Result<Vec<f32>>
where
    I: Iterator<Item = std::result::Result<f32, hound::Error>>,
{
    if channels == 1 {
        return samples
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into);
    }

    let mut mixed = Vec::with_capacity(frames);
    let mut iter = samples;
    loop {
        let mut sum = 0.0f32;
        for channel in 0..channels {
            match iter.next() {
                Some(Ok(sample)) => sum += sample,
                Some(Err(error)) => return Err(error.into()),
                None if channel == 0 => return Ok(mixed),
                None => return Ok(mixed),
            }
        }
        mixed.push(sum / channels as f32);
    }
}

mod resample;
pub(in crate::audio) use resample::{cubic, LowPass};
pub use resample::{resample, to_target_rate};

pub fn write_wav(path: &Path, samples: &[f32], sample_rate: u32) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .with_context(|| format!("cannot create {}", path.display()))?;
    for value in samples {
        let clamped = value.clamp(-1.0, 1.0);
        writer.write_sample((clamped * 32767.0) as i16)?;
    }
    writer.finalize()?;
    Ok(())
}

mod stream;
pub use stream::StreamResampler;

#[cfg(test)]
mod tests;
