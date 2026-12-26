use crate::audio::TARGET_RATE;
use crate::gate::{self, Voiceprint};
use crate::pipeline::RecognitionParts;

use super::{emit_event, Event, SharedEmit};

pub(super) fn gate_allows(
    parts: &RecognitionParts,
    voiceprint: Option<&Voiceprint>,
    threshold: f32,
    samples: &[f32],
    emit: &SharedEmit,
) -> bool {
    let Some(print) = voiceprint else {
        return true;
    };
    let Some(extractor) = &parts.extractor else {
        return true;
    };
    // A single short word gives an unreliable speaker embedding, which was
    // rejecting even the owner's own "hello"/"hi"/"claude". Only gate clips
    // that carry enough speech for the score to mean something.
    if !gate::enough_speech_for_gate(samples, TARGET_RATE) {
        return true;
    }
    match gate_from_embedding(
        extractor
            .embed(samples)
            .map(|embedding| print.score(&embedding)),
        threshold,
    ) {
        GateDecision::Allow => true,
        GateDecision::Reject => false,
        GateDecision::RejectEmbedFailed => {
            emit_event(
                emit,
                Event::Status("声纹特征提取失败，本段已忽略".to_string()),
            );
            false
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GateDecision {
    Allow,
    Reject,
    RejectEmbedFailed,
}

pub(super) fn gate_from_embedding(score: Option<f32>, threshold: f32) -> GateDecision {
    match score {
        Some(score) if score >= threshold => GateDecision::Allow,
        Some(_) => GateDecision::Reject,
        None => GateDecision::RejectEmbedFailed,
    }
}

pub(super) fn preview_raw_changed(raw: &str, last_raw: &str) -> bool {
    raw != last_raw
}
