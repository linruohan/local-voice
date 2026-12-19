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
        fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))?;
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

pub fn extract_speech(sherpa_vad: &Vad, samples: &[f32]) -> Vec<Vec<f32>> {
    let mut segments = Vec::new();
    for window in samples.chunks(512) {
        sherpa_vad.accept(window);
        while !sherpa_vad.is_empty() {
            if let Some(segment) = sherpa_vad.front() {
                segments.push(segment.samples);
            }
            sherpa_vad.pop();
        }
    }
    sherpa_vad.flush();
    while !sherpa_vad.is_empty() {
        if let Some(segment) = sherpa_vad.front() {
            segments.push(segment.samples);
        }
        sherpa_vad.pop();
    }
    segments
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
        let embedding = extractor
            .embed(clip)
            .with_context(|| format!("cannot compute a speaker embedding for clip {}", index + 1))?;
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
}
