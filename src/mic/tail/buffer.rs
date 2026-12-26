use std::path::PathBuf;

use crate::audio::TARGET_RATE;
use crate::pipeline::SHORT_UTTERANCE_SECONDS;

/// Whether a chunk carries speech-level energy (used when VAD is off).
pub(in crate::mic) fn chunk_rms(chunk: &[f32]) -> f32 {
    if chunk.is_empty() {
        return 0.0;
    }
    let energy: f32 = chunk.iter().map(|value| value * value).sum::<f32>() / chunk.len() as f32;
    energy.sqrt()
}

/// Audio window that trims its front lazily: samples that fall out of the
/// window are only compacted (memmoved) once they pile up past a threshold,
/// instead of shifting the whole multi-second buffer on every microphone
/// callback.
pub(in crate::mic) struct TrimBuffer {
    pub(in crate::mic) samples: Vec<f32>,
    /// Samples logically dropped from the front but not yet compacted away.
    pub(in crate::mic) dropped: usize,
    pub(in crate::mic) limit: usize,
}

impl TrimBuffer {
    /// Compact once at least this much dead prefix has accumulated.
    const COMPACT_THRESHOLD: usize = TARGET_RATE as usize;

    pub(in crate::mic) fn new(seconds: f32) -> Self {
        Self {
            samples: Vec::new(),
            dropped: 0,
            limit: (seconds * TARGET_RATE as f32) as usize,
        }
    }

    pub(in crate::mic) fn push(&mut self, chunk: &[f32]) {
        self.samples.extend_from_slice(chunk);
        let logical = self.samples.len() - self.dropped;
        if logical > self.limit {
            self.dropped += logical - self.limit;
            if self.dropped >= Self::COMPACT_THRESHOLD {
                self.samples.drain(0..self.dropped);
                self.dropped = 0;
            }
        }
    }

    pub(in crate::mic) fn len(&self) -> usize {
        self.samples.len() - self.dropped
    }

    pub(in crate::mic) fn as_slice(&self) -> &[f32] {
        &self.samples[self.dropped..]
    }

    pub(in crate::mic) fn clear(&mut self) {
        self.samples.clear();
        self.dropped = 0;
    }

    /// Move the live window out. Sessions shorter than the trim limit keep
    /// `dropped == 0`, so the fallback path can hand the buffer to the
    /// recognizer without copying every sample.
    pub(in crate::mic) fn take_samples(&mut self) -> Vec<f32> {
        if self.dropped == 0 {
            return std::mem::take(&mut self.samples);
        }
        let samples = self.as_slice().to_vec();
        self.clear();
        samples
    }
}

/// Whether the capture so far is a short single-utterance attempt.
pub(in crate::mic) fn short_utterance(session_audio: &TrimBuffer) -> bool {
    session_audio.len() < (SHORT_UTTERANCE_SECONDS * TARGET_RATE as f32) as usize
}

pub(in crate::mic) fn maybe_write_session_wav(samples: &[f32]) {
    if !cfg!(debug_assertions) || std::env::var_os("LOCAL_VOICE_CAPTURE_WAV").is_none() {
        return;
    }
    if samples.is_empty() {
        return;
    }
    let Some(base) = std::env::var_os("LOCAL_VOICE_HOME").or_else(|| std::env::var_os("APPDATA"))
    else {
        return;
    };
    let mut home = PathBuf::from(base);
    if std::env::var_os("LOCAL_VOICE_HOME").is_none() {
        home = home.join("local-voice");
    }
    let _ = std::fs::create_dir_all(&home);
    let _ = crate::audio::write_wav(&home.join("session_audio.wav"), samples, TARGET_RATE);
}
