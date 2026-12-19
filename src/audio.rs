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
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<std::result::Result<Vec<_>, _>>()
            .with_context(|| format!("cannot decode float samples in {}", path.display()))?,
        hound::SampleFormat::Int => {
            let bits = spec.bits_per_sample.clamp(1, 32);
            let scale = (1u64 << (bits - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|value| value.map(|sample| sample as f32 / scale))
                .collect::<std::result::Result<Vec<_>, _>>()
                .with_context(|| format!("cannot decode integer samples in {}", path.display()))?
        }
    };

    let samples = if channels == 1 {
        interleaved
    } else {
        let frames = interleaved.len() / channels;
        let mut mixed = Vec::with_capacity(frames);
        for frame in 0..frames {
            let base = frame * channels;
            let mut sum = 0.0f32;
            for channel in 0..channels {
                sum += interleaved[base + channel];
            }
            mixed.push(sum / channels as f32);
        }
        mixed
    };

    Ok(Clip {
        samples,
        sample_rate: spec.sample_rate,
    })
}

pub fn to_target_rate(clip: &Clip) -> Vec<f32> {
    if clip.sample_rate == TARGET_RATE {
        return clip.samples.clone();
    }
    resample(&clip.samples, clip.sample_rate, TARGET_RATE)
}

pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if input.is_empty() || from == 0 || to == 0 {
        return Vec::new();
    }
    if from == to {
        return input.to_vec();
    }

    let ratio = from as f64 / to as f64;
    let out_len = ((input.len() as f64) / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);

    for index in 0..out_len {
        let position = index as f64 * ratio;
        let base = position.floor() as isize;
        let fraction = (position - base as f64) as f32;
        let p0 = sample_at(input, base - 1);
        let p1 = sample_at(input, base);
        let p2 = sample_at(input, base + 1);
        let p3 = sample_at(input, base + 2);
        out.push(cubic(p0, p1, p2, p3, fraction));
    }

    out
}

fn sample_at(input: &[f32], index: isize) -> f32 {
    if index < 0 {
        input.first().copied().unwrap_or(0.0)
    } else if (index as usize) < input.len() {
        input[index as usize]
    } else {
        input.last().copied().unwrap_or(0.0)
    }
}

fn cubic(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let a = -0.5 * p0 + 1.5 * p1 - 1.5 * p2 + 0.5 * p3;
    let b = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    let c = -0.5 * p0 + 0.5 * p2;
    ((a * t + b) * t + c) * t + p1
}

pub struct StreamResampler {
    from: u32,
    to: u32,
    position: f64,
    buffer: Vec<f32>,
}

impl StreamResampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self {
            from,
            to,
            position: 0.0,
            buffer: Vec::new(),
        }
    }

    pub fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        if samples.is_empty() {
            return Vec::new();
        }
        if self.from == self.to {
            return samples.to_vec();
        }

        self.buffer.extend_from_slice(samples);
        let ratio = self.from as f64 / self.to as f64;
        let mut out = Vec::new();

        while self.position + 1.0 < self.buffer.len() as f64 {
            let base = self.position.floor() as usize;
            let fraction = (self.position - base as f64) as f32;
            let left = self.buffer[base];
            let right = self.buffer[base + 1];
            out.push(left + (right - left) * fraction);
            self.position += ratio;
        }

        let consumed = self.position.floor() as usize;
        if consumed > 0 && consumed <= self.buffer.len() {
            self.buffer.drain(0..consumed);
            self.position -= consumed as f64;
        }

        out
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_length_and_range() {
        let input: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.01).sin()).collect();
        let out = resample(&input, 48_000, 16_000);
        assert_eq!(out.len(), 16_000);
        assert!(out.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn streaming_resampler_matches_length() {
        let input: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.01).sin()).collect();
        let mut resampler = StreamResampler::new(48_000, 16_000);
        let mut out = Vec::new();
        for chunk in input.chunks(480) {
            out.extend(resampler.push(chunk));
        }
        assert!(out.len() >= 15_900 && out.len() <= 16_100, "{}", out.len());
    }
}
