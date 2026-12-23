use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::abi::{SpeakerExtractor, Vad};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Voiceprint {
    pub version: u32,
    pub dim: usize,
    pub sample_rate: u32,
    pub clips: usize,
    pub embedding: Vec<f32>,
}

impl Voiceprint {
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let text = serde_json::to_string_pretty(self)?;
        crate::fsutil::write_atomic(path, text)
            .with_context(|| format!("cannot write {}", path.display()))?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        let value: Voiceprint = serde_json::from_str(&text)
            .with_context(|| format!("{} is not a voiceprint file", path.display()))?;
        if value.embedding.is_empty() || value.dim == 0 {
            bail!("voiceprint {} has no embedding", path.display());
        }
        Ok(value)
    }

    pub fn score(&self, embedding: &[f32]) -> f32 {
        cosine(&self.embedding, embedding)
    }
}

pub fn cosine(left: &[f32], right: &[f32]) -> f32 {
    if left.len() != right.len() || left.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut left_norm = 0.0f32;
    let mut right_norm = 0.0f32;
    for (a, b) in left.iter().zip(right.iter()) {
        dot += a * b;
        left_norm += a * a;
        right_norm += b * b;
    }
    let denominator = left_norm.sqrt() * right_norm.sqrt();
    if denominator <= f32::EPSILON {
        0.0
    } else {
        dot / denominator
    }
}

pub fn normalize(values: &[f32]) -> Vec<f32> {
    let norm = values.iter().map(|value| value * value).sum::<f32>().sqrt();
    if norm <= f32::EPSILON {
        return values.to_vec();
    }
    values.iter().map(|value| value / norm).collect()
}

/// One voiced region, with `start` counted in samples from the beginning of
/// the clip that was fed to the detector.
#[derive(Debug, Clone)]
pub struct SpeechClip {
    pub start: i32,
    pub samples: Vec<f32>,
}

pub fn extract_speech(sherpa_vad: &Vad, samples: &[f32]) -> Vec<SpeechClip> {
    let mut segments = Vec::new();
    sherpa_vad.accept(samples);
    drain_vad(sherpa_vad, &mut segments);
    sherpa_vad.flush();
    drain_vad(sherpa_vad, &mut segments);
    segments
}

fn drain_vad(sherpa_vad: &Vad, segments: &mut Vec<SpeechClip>) {
    while !sherpa_vad.is_empty() {
        if let Some(segment) = sherpa_vad.front() {
            segments.push(SpeechClip {
                start: segment.start,
                samples: segment.samples,
            });
        }
        sherpa_vad.pop();
    }
}

pub fn join_speech(segments: Vec<SpeechClip>) -> Vec<f32> {
    let total = segments.iter().map(|clip| clip.samples.len()).sum();
    let mut joined = Vec::with_capacity(total);
    for clip in segments {
        joined.extend(clip.samples);
    }
    joined
}

/// Merge a short VAD fragment into a neighbour when the gap is tiny. File
/// transcription then spends fewer recognizer calls on leftover syllables,
/// while ordinary sentence gaps stay split.
pub const MERGE_SHORT_SECONDS: f32 = 1.0;
pub const MERGE_GAP_SECONDS: f32 = 0.45;
pub const MERGE_MAX_SECONDS: f32 = 20.0;

pub fn merge_short_neighbors(clips: Vec<SpeechClip>, sample_rate: u32) -> Vec<SpeechClip> {
    if clips.len() < 2 || sample_rate == 0 {
        return clips;
    }
    let short = (MERGE_SHORT_SECONDS * sample_rate as f32) as usize;
    let max_gap = (MERGE_GAP_SECONDS * sample_rate as f32) as i32;
    let max_len = (MERGE_MAX_SECONDS * sample_rate as f32) as usize;

    let mut merged = Vec::with_capacity(clips.len());
    let mut current: Option<SpeechClip> = None;
    for next in clips {
        let Some(mut active) = current.take() else {
            current = Some(next);
            continue;
        };
        let gap = next.start - (active.start + active.samples.len() as i32);
        let either_short = active.samples.len() < short || next.samples.len() < short;
        let combined = active.samples.len() + gap.max(0) as usize + next.samples.len();
        if either_short && gap >= 0 && gap <= max_gap && combined <= max_len {
            // Keep the original timeline: later gap checks and JSON
            // timestamps both assume start + samples.len() is the clip end.
            active
                .samples
                .extend(std::iter::repeat(0.0).take(gap as usize));
            active.samples.extend(next.samples);
            current = Some(active);
        } else {
            merged.push(active);
            current = Some(next);
        }
    }
    if let Some(active) = current {
        merged.push(active);
    }
    merged
}

pub fn build_enrollment(
    extractor: &SpeakerExtractor,
    clips: &[Vec<f32>],
    sample_rate: u32,
) -> Result<Voiceprint> {
    if clips.len() < ENROLLMENT_CLIP_COUNT {
        bail!(
            "enrollment needs at least {} clips, got {}",
            ENROLLMENT_CLIP_COUNT,
            clips.len()
        );
    }

    let mut embeddings: Vec<Vec<f32>> = Vec::new();
    let mut dim = 0usize;

    for (index, clip) in clips.iter().enumerate() {
        let seconds = clip.len() as f32 / sample_rate as f32;
        if seconds < ENROLLMENT_MIN_SPEECH_SECONDS {
            bail!(
                "clip {} has only {:.2}s of speech (minimum {:.1}s)",
                index + 1,
                seconds,
                ENROLLMENT_MIN_SPEECH_SECONDS
            );
        }
        if seconds > ENROLLMENT_MAX_CLIP_SECONDS {
            bail!(
                "clip {} has {:.1}s of speech (maximum {:.1}s)",
                index + 1,
                seconds,
                ENROLLMENT_MAX_CLIP_SECONDS
            );
        }
        let embedding = extractor.embed(clip).with_context(|| {
            format!("cannot compute a speaker embedding for clip {}", index + 1)
        })?;
        if embedding.is_empty() {
            bail!("clip {} produced an empty embedding", index + 1);
        }
        if dim == 0 {
            dim = embedding.len();
        } else if embedding.len() != dim {
            bail!("clip {} produced an inconsistent embedding size", index + 1);
        }
        embeddings.push(normalize(&embedding));
    }

    let mut mean = vec![0.0f32; dim];
    for embedding in &embeddings {
        for (slot, value) in mean.iter_mut().zip(embedding.iter()) {
            *slot += value;
        }
    }
    for slot in mean.iter_mut() {
        *slot /= embeddings.len() as f32;
    }
    let mean = normalize(&mean);

    let mut worst = 1.0f32;
    for embedding in &embeddings {
        let mut rest = vec![0.0f32; dim];
        for other in &embeddings {
            if std::ptr::eq(other, embedding) {
                continue;
            }
            for (slot, value) in rest.iter_mut().zip(other.iter()) {
                *slot += value;
            }
        }
        if embeddings.len() > 1 {
            for slot in rest.iter_mut() {
                *slot /= (embeddings.len() - 1) as f32;
            }
        }
        let similarity = cosine(embedding, &normalize(&rest));
        if similarity < worst {
            worst = similarity;
        }
    }

    if worst < ENROLLMENT_MIN_SELF_SCORE {
        bail!(
            "the enrollment clips sound inconsistent (self score {:.2} < {:.2}); record them again with the same microphone",
            worst,
            ENROLLMENT_MIN_SELF_SCORE
        );
    }

    Ok(Voiceprint {
        version: 1,
        dim,
        sample_rate,
        clips: embeddings.len(),
        embedding: mean,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosine_is_one_for_same_direction() {
        let a = vec![1.0, 2.0, 3.0];
        assert!((cosine(&a, &a) - 1.0).abs() < 1e-6);
        assert!(cosine(&a, &[-1.0, -2.0, -3.0]) < -0.99);
    }

    #[test]
    fn threshold_table_matches_defaults() {
        assert_eq!(thresholds("standard").unwrap().threshold, 0.5);
        assert_eq!(thresholds("relaxed").unwrap().threshold, 0.42);
        assert_eq!(thresholds("strict").unwrap().continue_threshold, 0.45);
        assert!(thresholds("loose").is_err());
    }

    #[test]
    fn short_clips_skip_the_voiceprint_gate() {
        let rate = 16_000u32;
        let short = vec![0.1f32; rate as usize / 2];
        assert!(!enough_speech_for_gate(&short, rate));
        let long = vec![0.1f32; rate as usize * 2];
        assert!(enough_speech_for_gate(&long, rate));
        // Silence padding must not make a short word look like enough speech.
        let mut padded = vec![0.0f32; rate as usize];
        padded[..rate as usize / 4].copy_from_slice(&vec![0.1f32; rate as usize / 4]);
        assert!(!enough_speech_for_gate(&padded, rate));
    }

    #[test]
    fn merge_short_neighbors_joins_only_tiny_gaps() {
        let rate = 16_000u32;
        let clips = vec![
            SpeechClip {
                start: 0,
                samples: vec![0.1; 8_000],
            },
            SpeechClip {
                start: 8_000 + 3_200,
                samples: vec![0.2; 24_000],
            },
            SpeechClip {
                start: 8_000 + 3_200 + 24_000 + 16_000,
                samples: vec![0.3; 4_000],
            },
        ];
        let merged = merge_short_neighbors(clips, rate);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].start, 0);
        assert_eq!(merged[0].samples.len(), 32_000 + 3_200);
        assert!(merged[0].samples[8_000..8_000 + 3_200]
            .iter()
            .all(|sample| *sample == 0.0));
        assert_eq!(
            merged[0].start + merged[0].samples.len() as i32,
            8_000 + 3_200 + 24_000
        );
        assert_eq!(merged[1].samples.len(), 4_000);
    }
}
