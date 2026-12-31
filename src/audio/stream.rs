use super::{cubic, LowPass};

pub struct StreamResampler {
    from: u32,
    to: u32,
    /// Fixed-point phase: upper 32 bits index into the live buffer, lower 32
    /// bits are the cubic fraction. Avoids f64 multiplies/floors per sample.
    phase: u64,
    step: u64,
    buffer: Vec<f32>,
    /// First live sample in `buffer`; consumed prefix is compacted lazily.
    start: usize,
    /// Last consumed sample, used as the cubic `p0` at the live window edge.
    prev: f32,
    has_prev: bool,
    filtered: Vec<f32>,
    /// Silence used to drain the interpolator; reused across captures.
    flush_pad: Vec<f32>,
    /// Anti-aliasing filter used when downsampling so high frequencies do not
    /// fold into the speech band.
    low_pass: Option<LowPass>,
}

impl StreamResampler {
    pub fn new(from: u32, to: u32) -> Self {
        let low_pass = if from > to {
            Some(LowPass::new(from, to))
        } else {
            None
        };
        let step = if to == 0 {
            0
        } else {
            (((from as u128) << 32) / to as u128) as u64
        };
        Self {
            from,
            to,
            phase: 0,
            step,
            buffer: Vec::new(),
            start: 0,
            prev: 0.0,
            has_prev: false,
            filtered: Vec::new(),
            flush_pad: Vec::new(),
            low_pass,
        }
    }

    pub fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        self.push_into(samples, &mut out);
        out
    }

    /// Same as [`push`], but reuse `out` across capture polls.
    pub fn push_into(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        out.clear();
        if samples.is_empty() {
            return;
        }
        if self.from == self.to {
            out.extend_from_slice(samples);
            return;
        }

        match &mut self.low_pass {
            Some(filter) => filter.filter_into(samples, &mut self.filtered),
            None => {
                self.filtered.clear();
                self.filtered.extend_from_slice(samples);
            }
        }
        self.buffer.extend_from_slice(&self.filtered);
        if self.step == 0 {
            return;
        }
        if out.capacity() < 64 {
            out.reserve(64);
        }

        loop {
            let live_len = self.buffer.len() - self.start;
            let base = (self.phase >> 32) as usize;
            // Cubic needs p3 at base+2, so wait until two samples past the
            // current position are available.
            if base + 2 >= live_len {
                break;
            }
            let fraction = (self.phase as u32) as f32 / 4_294_967_296.0;
            let live = &self.buffer[self.start..];
            let p0 = if base == 0 {
                if self.has_prev {
                    self.prev
                } else {
                    live[0]
                }
            } else {
                live[base - 1]
            };
            out.push(cubic(
                p0,
                live[base],
                live[base + 1],
                live[base + 2],
                fraction,
            ));
            self.phase = self.phase.wrapping_add(self.step);
        }

        let live_len = self.buffer.len() - self.start;
        let consumed = (self.phase >> 32) as usize;
        if consumed > 0 && consumed <= live_len {
            self.prev = self.buffer[self.start + consumed - 1];
            self.has_prev = true;
            self.start += consumed;
            self.phase &= 0xffff_ffff;
            if self.start >= 4096 && self.start * 2 >= self.buffer.len() {
                self.buffer.drain(0..self.start);
                self.start = 0;
            }
        }
    }

    /// Emit the samples still sitting in the interpolator and low-pass delay
    /// lines. A few milliseconds of silence is enough to drain them.
    pub fn flush_into(&mut self, out: &mut Vec<f32>) {
        out.clear();
        if self.from == self.to {
            return;
        }
        let pad = (self.from as usize / 200).max(16);
        if self.flush_pad.len() != pad {
            self.flush_pad.resize(pad, 0.0);
        }
        let zeros = std::mem::take(&mut self.flush_pad);
        self.push_into(&zeros, out);
        self.flush_pad = zeros;
    }
}
