//! Long-dictation pause splits. Original PCM stays intact; only the decoder
//! stream is reset after a committed segment.

use crate::audio::TARGET_RATE;

const SAMPLE_RATE: usize = TARGET_RATE as usize;

/// Permit a split after 8 s of speech plus a 480 ms pause, or at 20 s even
/// in steady noise.
pub fn accept_pause(samples: usize, seen: bool, quiet_ms: u32) -> bool {
    samples >= 20 * SAMPLE_RATE || (samples >= 8 * SAMPLE_RATE && seen && quiet_ms >= 480)
}

pub fn append_segment(out: &mut String, part: &str) {
    let part = part.trim();
    if part.is_empty() {
        return;
    }
    let space = out.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric)
        && part
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric);
    if space {
        out.push(' ');
    }
    out.push_str(part);
}

#[derive(Default)]
pub struct LongState {
    pub enabled: bool,
    pub committed: String,
    segment_samples: usize,
    seen: bool,
    quiet_ms: u32,
}

impl LongState {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }

    pub fn reset(&mut self) {
        let enabled = self.enabled;
        *self = Self {
            enabled,
            ..Self::default()
        };
    }

    pub fn observe(&mut self, samples: &[f32]) {
        if !self.enabled || samples.is_empty() {
            return;
        }
        self.segment_samples = self.segment_samples.saturating_add(samples.len());
        let energy = samples.iter().map(|value| value * value).sum::<f32>() / samples.len() as f32;
        if energy.sqrt() >= 0.02 {
            self.seen = true;
            self.quiet_ms = 0;
        } else {
            self.quiet_ms = self
                .quiet_ms
                .saturating_add((samples.len() as u32 * 1000) / TARGET_RATE);
        }
    }

    pub fn should_split(&self, raw: &str, endpoint: bool) -> bool {
        if !self.enabled || raw.trim().is_empty() {
            return false;
        }
        // Twenty seconds still splits even if the recognizer never lights the endpoint.
        if self.segment_samples >= 20 * SAMPLE_RATE {
            return true;
        }
        endpoint && accept_pause(self.segment_samples, self.seen, self.quiet_ms)
    }

    pub fn commit(&mut self, raw: &str) {
        append_segment(&mut self.committed, raw);
        self.segment_samples = 0;
        self.seen = false;
        self.quiet_ms = 0;
    }

    pub fn finish_raw(&self, tail: &str) -> String {
        let mut text = self.committed.clone();
        append_segment(&mut text, tail);
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_split_needs_length_speech_and_quiet() {
        let sec = SAMPLE_RATE;
        assert!(!accept_pause(7 * sec, true, 1600));
        assert!(!accept_pause(8 * sec, true, 479));
        assert!(!accept_pause(8 * sec, false, 1200));
        assert!(accept_pause(8 * sec, true, 480));
        assert!(accept_pause(20 * sec, false, 0));
        let mut state = LongState::new(true);
        state.observe(&vec![0.1; 8 * sec]);
        state.observe(&vec![0.0; SAMPLE_RATE / 2]);
        assert!(!state.should_split("今天开会", false));
        assert!(state.should_split("今天开会", true));
        let mut stuck = LongState::new(true);
        stuck.observe(&vec![0.1; 20 * sec]);
        assert!(stuck.should_split("今天开会", false));
    }

    #[test]
    fn committed_segments_keep_ascii_spacing() {
        let mut text = String::new();
        append_segment(&mut text, "hello");
        append_segment(&mut text, "world");
        append_segment(&mut text, "今天");
        assert_eq!(text, "hello world今天");
    }
}
