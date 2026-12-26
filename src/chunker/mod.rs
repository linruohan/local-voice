pub const WINDOW_SECONDS: f32 = 28.0;
pub const OVERLAP_SECONDS: f32 = 10.0;
pub const ENERGY_WINDOW_SECONDS: f32 = 0.2;
pub const ENERGY_STEP_SECONDS: f32 = 0.02;
pub const MIN_WINDOW_SAMPLES: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub fn split(samples: &[f32], sample_rate: usize) -> Vec<Span> {
    if samples.is_empty() || sample_rate == 0 {
        return Vec::new();
    }

    let window = ((WINDOW_SECONDS * sample_rate as f32).round() as usize).max(MIN_WINDOW_SAMPLES);
    let overlap = (OVERLAP_SECONDS * sample_rate as f32).round() as usize;

    let mut spans = Vec::new();
    let mut cursor = 0usize;

    while samples.len() - cursor > window {
        let search_start = cursor + window - overlap.min(window);
        let search_end = cursor + window;
        let split_at = quietest_point(samples, sample_rate, search_start, search_end);
        spans.push(Span {
            start: cursor,
            end: split_at,
        });
        cursor = split_at;
    }

    spans.push(Span {
        start: cursor,
        end: samples.len(),
    });
    spans
}

fn quietest_point(samples: &[f32], sample_rate: usize, low: usize, high: usize) -> usize {
    let window = ((ENERGY_WINDOW_SECONDS * sample_rate as f32).round() as usize).max(1);
    let step = ((ENERGY_STEP_SECONDS * sample_rate as f32).round() as usize).max(1);
    let lower = low.min(samples.len());
    let upper = high.min(samples.len());

    let mut cut = upper;
    let mut cursor = lower;
    if cursor + window > upper {
        return cut.max(lower).min(upper);
    }

    let mut energy = 0.0f32;
    for value in &samples[cursor..cursor + window] {
        energy += value * value;
    }
    let mut best = energy;
    cut = cursor + window / 2;
    cursor += step;

    while cursor + window <= upper {
        let leaving = cursor - step;
        for value in &samples[leaving..cursor] {
            energy -= value * value;
        }
        let entering = cursor + window - step;
        for value in &samples[entering..cursor + window] {
            energy += value * value;
        }
        if energy <= best {
            best = energy;
            cut = cursor + window / 2;
        }
        cursor += step;
    }

    cut.max(lower).min(upper)
}

mod join;
pub use join::{clean_text, join_pieces, normalize_language};

#[cfg(test)]
mod tests;
