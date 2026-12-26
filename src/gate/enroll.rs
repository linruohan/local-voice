use anyhow::{bail, Context, Result};

use crate::abi::SpeakerExtractor;

use super::{
    cosine, normalize, Voiceprint, ENROLLMENT_CLIP_COUNT, ENROLLMENT_MAX_CLIP_SECONDS,
    ENROLLMENT_MIN_SELF_SCORE, ENROLLMENT_MIN_SPEECH_SECONDS,
};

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
