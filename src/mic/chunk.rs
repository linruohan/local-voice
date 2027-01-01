//! Shared per-chunk audio path used by the live capture loop and the
//! post-release tail: VAD, peak/RMS tracking, buffering and streaming sends.
//!
//! `ingest` runs the checks that decide whether to keep capturing and
//! `publish` stores/sends the chunk; keeping them separate lets the capture
//! loop stop on silence before publishing that last silent chunk, matching
//! the original control flow.

use crate::abi::Vad;
use crate::audio::TARGET_RATE;
use crate::dsp::{HighPass, Params};
use crate::pipeline::VAD_BUFFER_SECONDS;

use super::preview::{PreviewMsg, PreviewTx};
use super::stream::{send_filtered_stream_audio, RmsGate, StreamChunker};
use super::tail::{chunk_rms, TrimBuffer};
use super::PARTIAL_WINDOW_SECONDS;

pub(in crate::mic) struct ChunkPipeline {
    pub(in crate::mic) partial_buffer: TrimBuffer,
    pub(in crate::mic) session_audio: TrimBuffer,
    pub(in crate::mic) stream_chunks: StreamChunker,
    pub(in crate::mic) preview_hp: HighPass,
    pub(in crate::mic) preview_buf: Vec<f32>,
    pub(in crate::mic) speech_gate: RmsGate,
    pub(in crate::mic) speaking: bool,
}

#[derive(Debug, Clone, Copy)]
pub(in crate::mic) struct ChunkStats {
    pub(in crate::mic) rms: f32,
    pub(in crate::mic) active: bool,
    pub(in crate::mic) chunk_ms: u32,
    pub(in crate::mic) speaking_started: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::mic) enum PartialMode {
    Skip,
    Speaking,
    All,
}

impl ChunkPipeline {
    pub(in crate::mic) fn new() -> Self {
        Self {
            partial_buffer: TrimBuffer::new(PARTIAL_WINDOW_SECONDS),
            session_audio: TrimBuffer::new(VAD_BUFFER_SECONDS),
            stream_chunks: StreamChunker::new(),
            preview_hp: HighPass::new(TARGET_RATE, Params::default().high_pass_hz),
            preview_buf: Vec::new(),
            speech_gate: RmsGate::default(),
            speaking: false,
        }
    }

    /// Reset per-capture state while keeping the allocated buffers for the
    /// next press.
    pub(in crate::mic) fn reset(&mut self) {
        self.partial_buffer.clear();
        self.session_audio.clear();
        self.stream_chunks.reset();
        self.preview_hp = HighPass::new(TARGET_RATE, Params::default().high_pass_hz);
        self.preview_buf.clear();
        self.speech_gate.reset();
        self.speaking = false;
    }

    /// Run VAD and energy tracking for one chunk and store it in the session
    /// buffer. `gate_active` uses the speech gate for auto-stop detection
    /// (only when VAD is off) so the chunk is scanned once.
    pub(in crate::mic) fn ingest(
        &mut self,
        chunk: &[f32],
        vad: &Vad,
        use_vad: bool,
        gate_active: bool,
        push_session: bool,
        peak: &mut f32,
    ) -> ChunkStats {
        let was_speaking = self.speaking;
        if use_vad {
            vad.accept(chunk);
            self.speaking = vad.detected();
        } else {
            self.speaking = true;
        }
        let rms = if gate_active {
            self.speech_gate.observe_with_rms(chunk)
        } else {
            chunk_rms(chunk)
        };
        *peak = peak.max(rms);
        let active = if use_vad {
            self.speaking && rms > 0.008_f32.max(*peak * 0.08)
        } else {
            rms > 0.008_f32.max(*peak * 0.08)
        };
        if push_session {
            self.session_audio.push(chunk);
        }
        ChunkStats {
            rms,
            active,
            chunk_ms: (chunk.len() as u32 * 1000) / TARGET_RATE,
            speaking_started: self.speaking && !was_speaking,
        }
    }

    /// Store/send a chunk after `ingest`. `clear_partial_on_start` resets the
    /// partial window when speech begins in the live capture loop; the tail
    /// keeps the window continuous instead.
    pub(in crate::mic) fn publish(
        &mut self,
        chunk: &[f32],
        streaming: bool,
        partial_tx: &PreviewTx,
        partial_mode: PartialMode,
        clear_partial_on_start: bool,
        speaking_started: bool,
    ) {
        if streaming {
            send_filtered_stream_audio(
                partial_tx,
                &mut self.stream_chunks,
                &mut self.preview_hp,
                chunk,
                &mut self.preview_buf,
            );
        }
        if partial_mode != PartialMode::Skip {
            if clear_partial_on_start && speaking_started {
                self.partial_buffer.clear();
            }
            if partial_mode == PartialMode::All || self.speaking {
                self.partial_buffer.push(chunk);
            }
        }
    }

    pub(in crate::mic) fn flush_stream(&mut self, partial_tx: &PreviewTx) {
        if let Some(rest) = self.stream_chunks.flush() {
            partial_tx.send(PreviewMsg::Audio(rest));
        }
    }
}
