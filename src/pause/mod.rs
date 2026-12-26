//! Disposable draft polish during a mid-utterance pause.
//!
//! After about half a second of quiet, the current raw draft is formatted.
//! Speech resuming discards that work. The final text still comes from the
//! complete audio, and the cached draft is reused only when the raw text
//! is unchanged.

const QUIET_SAMPLES: usize = 480 * 16;
const STABLE_SAMPLES: usize = 160 * 16;
const FRAME: usize = 160;
const LIMIT: usize = 1024;
/// Same 10 ms energy gate as LocalDictation, scaled from i16 to f32.
const LOUD: f32 = 120.0 / 32768.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub raw: String,
    pub text: String,
}

#[derive(Default)]
pub struct Pause {
    quiet: usize,
    stable: usize,
    candidate: Option<Draft>,
}

impl Pause {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn observe(
        &mut self,
        pcm: &[f32],
        changed: bool,
        raw: &str,
        finishing: bool,
        build: impl FnOnce() -> String,
    ) {
        if changed {
            self.candidate = None;
            self.stable = 0;
        } else {
            self.stable = self.stable.saturating_add(pcm.len());
        }
        for frame in pcm.chunks(FRAME) {
            let energy: f32 = frame.iter().map(|sample| sample * sample).sum();
            if energy > frame.len() as f32 * LOUD * LOUD {
                self.candidate = None;
                self.quiet = 0;
            } else {
                self.quiet = self.quiet.saturating_add(frame.len());
            }
        }
        if !finishing
            && self.quiet >= QUIET_SAMPLES
            && self.stable >= STABLE_SAMPLES
            && !raw.is_empty()
            && raw.len() <= LIMIT
            && self.candidate.is_none()
        {
            self.candidate = Some(Draft {
                raw: raw.to_string(),
                text: build(),
            });
        }
    }

    pub fn take(&mut self, raw: &str) -> Option<String> {
        match self.candidate.take() {
            Some(draft) if draft.raw == raw => Some(draft.text),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
