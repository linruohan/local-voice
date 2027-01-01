use std::borrow::Cow;

use serde::Serialize;

use crate::abi::VadParams;

pub const VAD_THRESHOLD: f32 = 0.5;
pub const VAD_MIN_SILENCE: f32 = 0.25;
pub const VAD_MIN_SPEECH: f32 = 0.25;
pub const VAD_MAX_SPEECH: f32 = 20.0;
pub const VAD_WINDOW_SIZE: i32 = 512;
pub const VAD_BUFFER_SECONDS: f32 = 30.0;

/// Single-word clips come out of the VAD trimmed too tight and the ASR
/// mis-recognizes them ("hi" -> "はい" etc.). A little silence on both sides,
/// as in natural speech, restores accuracy; longer clips are left untouched.
pub const SHORT_CLIP_SECONDS: f32 = 1.0;
pub const PAD_LEAD_SECONDS: f32 = 0.2;
pub const PAD_TRAIL_SECONDS: f32 = 0.5;

/// Captures shorter than this are a single short utterance ("hello", "hi").
/// They are transcribed whole, with their natural pauses, instead of being
/// cut into tight VAD fragments that the ASR mis-recognizes.
pub const SHORT_UTTERANCE_SECONDS: f32 = 4.0;

/// Pad a short clip with silence for the ASR. Long clips are borrowed back
/// without copying, so the hot path pays nothing.
pub fn padded_for_asr(samples: &[f32], sample_rate: u32) -> Cow<'_, [f32]> {
    let seconds = samples.len() as f32 / sample_rate.max(1) as f32;
    if samples.is_empty() || seconds >= SHORT_CLIP_SECONDS {
        return Cow::Borrowed(samples);
    }
    let lead = (PAD_LEAD_SECONDS * sample_rate as f32) as usize;
    let trail = (PAD_TRAIL_SECONDS * sample_rate as f32) as usize;
    let mut out = vec![0.0f32; lead + samples.len() + trail];
    out[lead..lead + samples.len()].copy_from_slice(samples);
    Cow::Owned(out)
}

/// Same as [`padded_for_asr`], but reuse `buf` when padding is needed.
pub(in crate::pipeline) fn padded_for_asr_into<'a>(
    samples: &'a [f32],
    sample_rate: u32,
    buf: &'a mut Vec<f32>,
) -> Cow<'a, [f32]> {
    let seconds = samples.len() as f32 / sample_rate.max(1) as f32;
    if samples.is_empty() || seconds >= SHORT_CLIP_SECONDS {
        return Cow::Borrowed(samples);
    }
    let lead = (PAD_LEAD_SECONDS * sample_rate as f32) as usize;
    let trail = (PAD_TRAIL_SECONDS * sample_rate as f32) as usize;
    buf.clear();
    buf.resize(lead + samples.len() + trail, 0.0);
    buf[lead..lead + samples.len()].copy_from_slice(samples);
    Cow::Borrowed(buf.as_slice())
}

/// The raw audio under a speech clip (start in samples, length in samples),
/// when it lies inside `raw`: the voiceprint gate reads this slice so it
/// always scores the audio as it was recorded, not the cleaned copy.
pub(in crate::pipeline) fn raw_under(raw: &[f32], start: i32, len: usize) -> Option<&[f32]> {
    let start = usize::try_from(start).ok()?;
    raw.get(start..start.checked_add(len)?)
}

/// Sound processing before a recognition request: the 80 Hz high-pass, one
/// gain from the speech it finds, and the limiter
/// ([`crate::dsp::process_file`]). `None` when the switch is off: the audio
/// is recognized as it came (the voiceprint gate always scores the original
/// audio, never this copy).
pub fn cleaned_for_asr(samples: &[f32], sample_rate: u32, clean: bool) -> Option<Vec<f32>> {
    if !clean {
        return None;
    }
    Some(crate::dsp::process_file(samples, sample_rate, &crate::dsp::Params::default()).0)
}

/// The VAD tuning used across the app, as one bundle for `Vad::new`.
pub const VAD_PARAMS: VadParams = VadParams {
    threshold: VAD_THRESHOLD,
    min_silence: VAD_MIN_SILENCE,
    min_speech: VAD_MIN_SPEECH,
    max_speech: VAD_MAX_SPEECH,
    window_size: VAD_WINDOW_SIZE,
    buffer_seconds: VAD_BUFFER_SECONDS,
};

#[derive(Debug, Clone, Serialize)]
pub struct SegmentReport {
    pub start: f32,
    pub end: f32,
    pub text: String,
    pub lang: Option<String>,
    pub speaker_score: Option<f32>,
    pub rejected: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub text: String,
    pub duration: f32,
    pub segments: Vec<SegmentReport>,
    pub rejected_seconds: f32,
}

mod clip;
mod engine;
mod parts;
mod transcribe;
pub use engine::{Engine, EngineOptions};
pub use parts::RecognitionParts;

pub fn default_threads() -> i32 {
    let count = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(2);
    count.clamp(1, 4) as i32
}

#[cfg(test)]
mod tests;
