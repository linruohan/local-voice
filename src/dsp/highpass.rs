//! The high-pass filter and the peak limiter of the sound stage.

use super::params::db_to_gain;

/// The quality factors of the two second-order sections of a fourth-order
/// Butterworth filter: 1 / (2·cos(π/8)) and 1 / (2·cos(3π/8)).
const BUTTERWORTH_Q: [f64; 2] = [0.541_196_100_146_197, 1.306_562_964_876_376_6];

/// How much of the start (20 ms at 16 kHz) gives the offset the filter
/// settles on before its first sample.
const PRIME_SAMPLES: usize = 320;

/// One second-order section in transposed direct form II, coefficients
/// normalised by a0.
#[derive(Debug, Clone)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    s1: f64,
    s2: f64,
}

impl Biquad {
    /// RBJ's (Audio EQ Cookbook) high-pass section at `hz` for `rate`, with
    /// quality factor `q` (bilinear transform, prewarped).
    fn high_pass(rate: f64, hz: f64, q: f64) -> Self {
        let w = 2.0 * std::f64::consts::PI * hz / rate;
        let (cw, alpha) = (w.cos(), w.sin() / (2.0 * q));
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 + cw) / 2.0 / a0,
            b1: -(1.0 + cw) / a0,
            b2: (1.0 + cw) / 2.0 / a0,
            a1: -2.0 * cw / a0,
            a2: (1.0 - alpha) / a0,
            s1: 0.0,
            s2: 0.0,
        }
    }

    fn step(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.s1;
        self.s1 = self.b1 * x - self.a1 * y + self.s2;
        self.s2 = self.b2 * x - self.a2 * y;
        y
    }

    /// Put the section in the state it reaches after a constant input `x0`
    /// forever: its output is 0 (a high-pass passes no DC), so the first
    /// samples carry no step from 0 to the input's offset.
    fn settle(&mut self, x0: f64) {
        self.s2 = self.b2 * x0;
        self.s1 = self.b1 * x0 + self.s2;
    }

    /// The section's gain at `hz`.
    fn response(&self, rate: f64, hz: f64) -> f64 {
        let w = 2.0 * std::f64::consts::PI * hz / rate;
        let (sin, cos) = (w.sin(), w.cos());
        // z⁻¹ = cos w − i sin w; z⁻² = (z⁻¹)².
        let z1 = (cos, -sin);
        let z2 = (cos * cos - sin * sin, -2.0 * cos * sin);
        let mul = |a: f64, b: (f64, f64)| (a * b.0, a * b.1);
        let add = |a: (f64, f64), b: (f64, f64)| (a.0 + b.0, a.1 + b.1);
        let num = add(add((self.b0, 0.0), mul(self.b1, z1)), mul(self.b2, z2));
        let den = add(add((1.0, 0.0), mul(self.a1, z1)), mul(self.a2, z2));
        let (nr, ni) = num;
        let (dr, di) = den;
        let d2 = dr * dr + di * di;
        let re = (nr * dr + ni * di) / d2;
        let im = (ni * dr - nr * di) / d2;
        (re * re + im * im).sqrt()
    }
}

/// A fourth-order Butterworth high-pass filter (two biquads, −24 dB per
/// octave) over 16 kHz mono samples. It keeps its state between calls, so a
/// stream filtered chunk by chunk comes out the same as the whole recording
/// filtered at once (when the first chunk has at least 20 ms). Not safe for
/// concurrent use.
#[derive(Debug, Clone)]
pub struct HighPass {
    rate: f64,
    sections: [Biquad; 2],
    primed: bool,
    /// Output samples past full scale that were clamped (only an input at
    /// full scale with strong low frequencies does that).
    pub clipped: usize,
}

impl HighPass {
    /// A filter at `hz` for mono audio at `rate` Hz (0: 16 kHz; `hz` <= 0:
    /// 80 Hz). `hz` is held under a fifth of the rate.
    pub fn new(rate: u32, hz: f64) -> Self {
        let rate = rate as f64;
        let hz = if hz > 0.0 {
            hz.min(rate / 5.0)
        } else {
            DEFAULT_HZ
        };
        let sections = [
            Biquad::high_pass(rate, hz, BUTTERWORTH_Q[0]),
            Biquad::high_pass(rate, hz, BUTTERWORTH_Q[1]),
        ];
        Self {
            rate,
            sections,
            primed: false,
            clipped: 0,
        }
    }

    /// The filter's gain at `hz` (1 is 0 dB), from its coefficients.
    pub fn response(&self, hz: f64) -> f64 {
        self.sections[0].response(self.rate, hz) * self.sections[1].response(self.rate, hz)
    }

    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        self.process_into(input, &mut out);
        out
    }

    /// Filter `input` into `out`. The first call settles the filter on the
    /// mean of its first 20 ms, so a DC offset does not ring at the start.
    pub fn process_into(&mut self, input: &[f32], out: &mut Vec<f32>) {
        out.clear();
        out.reserve(input.len());
        if input.is_empty() {
            return;
        }
        if !self.primed {
            self.primed = true;
            let take = input.len().min(PRIME_SAMPLES);
            let mean: f64 =
                input[..take].iter().map(|value| *value as f64).sum::<f64>() / take as f64;
            self.sections[0].settle(mean);
            // The second section's input is the first's output: 0.
        }
        for &sample in input {
            let first = self.sections[0].step(sample as f64);
            let y = self.sections[1].step(first);
            let v = if y > 1.0 {
                self.clipped += 1;
                1.0
            } else if y < -1.0 {
                self.clipped += 1;
                -1.0
            } else {
                y
            };
            out.push(v as f32);
        }
    }
}

const DEFAULT_HZ: f64 = 80.0;

/// A peak limiter without look-ahead: a sample that would go past the
/// ceiling sets the gain so it lands on it, and the gain then recovers
/// toward 1 with the release's time constant. No sample goes out louder
/// than the ceiling.
#[derive(Debug, Clone)]
pub struct Limiter {
    ceil: f64,
    rel: f64,
    g: f64,
    /// Samples that were turned down.
    pub limited: usize,
}

impl Limiter {
    pub fn new(rate: u32, ceiling_db: f64, release_ms: f64) -> Self {
        let rate = rate.max(1) as f64;
        Self {
            ceil: db_to_gain(ceiling_db),
            rel: (-1000.0 / (release_ms * rate)).exp(),
            g: 1.0,
            limited: 0,
        }
    }

    pub fn step(&mut self, x: f32) -> f32 {
        self.g = 1.0 - (1.0 - self.g) * self.rel;
        let magnitude = (x as f64).abs();
        if magnitude * self.g > self.ceil {
            self.g = self.ceil / magnitude;
            self.limited += 1;
        }
        (x as f64 * self.g) as f32
    }
}
