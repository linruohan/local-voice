use crate::abi::Vad;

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
                .extend(std::iter::repeat_n(0.0, gap as usize));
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
