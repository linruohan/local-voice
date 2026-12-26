use anyhow::Result;

use crate::audio::TARGET_RATE;
use crate::dsp::HighPass;

use crate::mic::preview::{PreviewMsg, PreviewTx};
use crate::mic::{STARTUP_CHUNK, STARTUP_SAMPLES, STREAM_CHUNK};

/// Re-chunk streaming audio so the first 1.6 s is fed in 30 ms blocks.
pub(in crate::mic) struct StreamChunker {
    pub(in crate::mic) pending: Vec<f32>,
    pub(in crate::mic) startup_remaining: usize,
}

impl StreamChunker {
    pub(in crate::mic) fn new() -> Self {
        Self {
            pending: Vec::new(),
            startup_remaining: STARTUP_SAMPLES,
        }
    }

    pub(in crate::mic) fn realign(&mut self) {
        self.startup_remaining = STARTUP_SAMPLES;
    }

    #[cfg(test)]
    pub(in crate::mic) fn push(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        self.pending.extend_from_slice(samples);
        let mut blocks = Vec::new();
        while let Some(block) = self.take_full() {
            blocks.push(block);
        }
        blocks
    }

    #[cfg(test)]
    pub(in crate::mic) fn take_full(&mut self) -> Option<Vec<f32>> {
        self.take_full_into(Vec::new()).ok()
    }

    pub(in crate::mic) fn take_full_into(
        &mut self,
        mut block: Vec<f32>,
    ) -> Result<Vec<f32>, Vec<f32>> {
        let size = match self.startup_remaining {
            STARTUP_SAMPLES => STARTUP_CHUNK,
            0 => STREAM_CHUNK,
            remaining => remaining.min(STREAM_CHUNK),
        };
        if self.pending.len() < size {
            return Err(block);
        }
        self.startup_remaining = self.startup_remaining.saturating_sub(size);
        block.clear();
        block.extend(self.pending.drain(..size));
        Ok(block)
    }

    pub(in crate::mic) fn flush(&mut self) -> Option<Vec<f32>> {
        if self.pending.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.pending))
        }
    }
}

pub(in crate::mic) fn send_stream_audio(
    tx: &PreviewTx,
    chunker: &mut StreamChunker,
    samples: &[f32],
) {
    chunker.pending.extend_from_slice(samples);
    loop {
        let buf = tx.take_audio_buf(STREAM_CHUNK.max(STARTUP_CHUNK));
        match chunker.take_full_into(buf) {
            Ok(block) => tx.send(PreviewMsg::Audio(block)),
            Err(buf) => {
                tx.recycle_audio(buf);
                break;
            }
        }
    }
}

/// Feed the live draft model the same 80 Hz high-pass the final audio gets
/// before SenseVoice (Voxt filters its stream before the model as well), so
/// mains hum and DC do not colour the draft. The level/limiter stage stays
/// on the final path, which needs a whole clip to measure one gain.
pub(in crate::mic) fn send_filtered_stream_audio(
    tx: &PreviewTx,
    chunker: &mut StreamChunker,
    high_pass: &mut HighPass,
    samples: &[f32],
    filtered: &mut Vec<f32>,
) {
    high_pass.process_into(samples, filtered);
    send_stream_audio(tx, chunker, filtered);
}

/// Preview drafts wait until speech energy shows up in 2 of the last 3
/// 40 ms windows. Audio still feeds the stream so the final is complete.
#[derive(Debug, Default)]
pub(in crate::mic) struct RmsGate {
    pub(in crate::mic) recent: [bool; 3],
    pub(in crate::mic) filled: usize,
}

impl RmsGate {
    pub(in crate::mic) const CHUNK: usize = (TARGET_RATE as usize * 40) / 1000;
    const THRESHOLD: f32 = 0.02;

    pub(in crate::mic) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(in crate::mic) fn observe(&mut self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        for chunk in samples.chunks(Self::CHUNK.max(1)) {
            let energy = chunk.iter().map(|value| value * value).sum::<f32>() / chunk.len() as f32;
            let loud = energy.sqrt() >= Self::THRESHOLD;
            if self.filled < 3 {
                self.recent[self.filled] = loud;
                self.filled += 1;
            } else {
                self.recent[0] = self.recent[1];
                self.recent[1] = self.recent[2];
                self.recent[2] = loud;
            }
        }
    }

    pub(in crate::mic) fn allows_preview(&self) -> bool {
        self.recent.iter().filter(|loud| **loud).count() >= 2
    }
}
