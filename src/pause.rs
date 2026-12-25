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
mod tests {
    use super::*;

    fn ready() -> Pause {
        let mut state = Pause::default();
        for index in 0..20 {
            state.observe(&[0.0; 640], index == 0, "原稿", false, || "定稿".into());
        }
        assert_eq!(
            state.candidate.as_ref().map(|draft| draft.text.as_str()),
            Some("定稿")
        );
        state
    }

    #[test]
    fn reuse_requires_the_same_raw_text() {
        let mut state = ready();
        assert_eq!(state.take("原稿").as_deref(), Some("定稿"));
        assert!(state.take("原稿").is_none());
        assert!(ready().take("原稿。").is_none());
        assert!(Pause::default().take("原稿").is_none());
    }

    #[test]
    fn resume_or_revision_discards_the_draft() {
        let mut state = ready();
        state.observe(&[0.2; 160], false, "原稿", false, || panic!("premature"));
        assert!(state.take("原稿").is_none());

        let mut state = ready();
        state.observe(&[0.0; 640], true, "新稿", false, || panic!("premature"));
        assert!(state.take("原稿").is_none());

        let mut state = ready();
        for index in 0..12 {
            state.observe(&[0.0; 640], index == 0, "新稿", false, || "新稿。".into());
        }
        assert_eq!(state.take("新稿").as_deref(), Some("新稿。"));
    }

    #[test]
    fn empty_oversized_or_finishing_drafts_are_skipped() {
        for (raw, ending) in [
            (String::new(), false),
            ("文".repeat(400), false),
            ("短句".into(), true),
        ] {
            Pause::default().observe(&[0.0; QUIET_SAMPLES], false, &raw, ending, || {
                panic!("unexpected work")
            });
        }
    }
}
