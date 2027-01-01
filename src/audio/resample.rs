use super::{Clip, TARGET_RATE};

pub fn to_target_rate(clip: Clip) -> Vec<f32> {
    if clip.sample_rate == TARGET_RATE {
        return clip.samples;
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

    let filtered;
    let input = if from > to {
        let mut filter = LowPass::new(from, to);
        filtered = filter.filter(input);
        filtered.as_slice()
    } else {
        input
    };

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

pub(in crate::audio) fn cubic(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let a = -0.5 * p0 + 1.5 * p1 - 1.5 * p2 + 0.5 * p3;
    let b = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    let c = -0.5 * p0 + 0.5 * p2;
    ((a * t + b) * t + c) * t + p1
}

/// One biquad low-pass stage (RBJ cookbook coefficients). Two chained stages
/// give a 4th-order response with 24 dB/octave, enough to keep microphone
/// frequencies above the target Nyquist from folding into the speech band.
#[derive(Debug)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    pub(in crate::audio) fn new(source_rate: u32, cutoff: f32) -> Self {
        let q = std::f32::consts::SQRT_2 / 2.0; // Butterworth
        let w0 = 2.0 * std::f32::consts::PI * (cutoff / source_rate as f32);
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 - cos_w0) / 2.0) / a0,
            b1: (1.0 - cos_w0) / a0,
            b2: ((1.0 - cos_w0) / 2.0) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn step(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

#[derive(Debug)]
pub(in crate::audio) struct LowPass {
    stages: [Biquad; 2],
}

impl LowPass {
    /// Cutoff just under the target Nyquist: keeps the speech band intact
    /// while damping everything that would alias.
    pub(in crate::audio) fn new(from: u32, to: u32) -> Self {
        let cutoff = (to as f32 / 2.0) * 0.86;
        Self {
            stages: [Biquad::new(from, cutoff), Biquad::new(from, cutoff)],
        }
    }

    fn filter(&mut self, samples: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        self.filter_into(samples, &mut out);
        out
    }

    pub(in crate::audio) fn filter_into(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        out.clear();
        self.filter_append(samples, out);
    }

    /// Append the filtered samples to `out` without clearing its existing
    /// contents (used to filter straight into the resampler's live buffer).
    pub(in crate::audio) fn filter_append(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        out.reserve(samples.len());
        for &sample in samples {
            let first = self.stages[0].step(sample);
            out.push(self.stages[1].step(first));
        }
    }
}
