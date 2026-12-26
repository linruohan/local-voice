use anyhow::{bail, Result};

pub const ENROLLMENT_CLIP_COUNT: usize = 3;
pub const ENROLLMENT_MIN_SPEECH_SECONDS: f32 = 2.0;
pub const ENROLLMENT_MAX_CLIP_SECONDS: f32 = 30.0;
pub const ENROLLMENT_MIN_SELF_SCORE: f32 = 0.6;

#[derive(Debug, Clone, Copy)]
pub struct GateThresholds {
    pub threshold: f32,
    pub continue_threshold: f32,
}

pub fn thresholds(strictness: &str) -> Result<GateThresholds> {
    match strictness.trim().to_ascii_lowercase().as_str() {
        "relaxed" => Ok(GateThresholds {
            threshold: 0.42,
            continue_threshold: 0.32,
        }),
        "standard" | "" => Ok(GateThresholds {
            threshold: 0.5,
            continue_threshold: 0.4,
        }),
        "strict" => Ok(GateThresholds {
            threshold: 0.55,
            continue_threshold: 0.45,
        }),
        other => bail!("unknown strictness {other}; use relaxed, standard or strict"),
    }
}

/// Speaker embeddings need about a second of speech to be trustworthy: a
/// single short word scores low even from the owner's own voice, so the
/// voiceprint gate only applies once a clip carries this much speech.
pub const GATE_MIN_SPEECH_SECONDS: f32 = 1.0;

/// Duration of audible speech inside a clip (seconds): 20 ms energy frames
/// above a relative floor, so silence padding does not inflate the number.
pub fn active_speech_seconds(samples: &[f32], sample_rate: u32) -> f32 {
    if samples.is_empty() || sample_rate == 0 {
        return 0.0;
    }
    let frame = (sample_rate as usize / 50).max(1);
    let mut peak = 0.0f32;
    let mut energies = Vec::with_capacity(samples.len() / frame + 1);
    for chunk in samples.chunks(frame) {
        let sum: f32 = chunk.iter().map(|value| value * value).sum();
        let rms = (sum / chunk.len() as f32).sqrt();
        peak = peak.max(rms);
        energies.push(rms);
    }
    if peak <= f32::EPSILON {
        return 0.0;
    }
    let floor = (peak * 0.1).max(0.003);
    let active = energies.iter().filter(|rms| **rms >= floor).count();
    active as f32 * frame as f32 / sample_rate as f32
}

/// Whether a clip holds enough speech for the speaker-embedding gate to be
/// meaningful. Short single-word clips skip the gate instead of being
/// rejected on a noisy score.
pub fn enough_speech_for_gate(samples: &[f32], sample_rate: u32) -> bool {
    active_speech_seconds(samples, sample_rate) >= GATE_MIN_SPEECH_SECONDS
}

mod voiceprint;
pub use voiceprint::{cosine, normalize, Voiceprint};

mod enroll;
mod speech;
pub use enroll::build_enrollment;
pub use speech::{extract_speech, join_speech, merge_short_neighbors, SpeechClip};
pub use speech::{MERGE_GAP_SECONDS, MERGE_MAX_SECONDS, MERGE_SHORT_SECONDS};

#[cfg(test)]
mod tests;
