use super::{cubic, LowPass};

pub struct StreamResampler {
    from: u32,
    to: u32,
    position: f64,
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
        Self {
            from,
            to,
            position: 0.0,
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
        let ratio = self.from as f64 / self.to as f64;

        loop {
            let live_len = self.buffer.len() - self.start;
            // Cubic needs p3 at base+2, so wait until two samples past the
            // current position are available.
            if self.position + 2.0 >= live_len as f64 {
                break;
            }
            let base = self.position.floor() as usize;
            let fraction = (self.position - base as f64) as f32;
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
            self.position += ratio;
        }

        let live_len = self.buffer.len() - self.start;
        let consumed = self.position.floor() as usize;
        if consumed > 0 && consumed <= live_len {
            self.prev = self.buffer[self.start + consumed - 1];
            self.has_prev = true;
            self.start += consumed;
            self.position -= consumed as f64;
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
