//! Streaming draft state: what the live X-ASR preview has shown so far and
//! the pause bookkeeping around it. The final text never comes from the
//! streaming model — it is recognized again with SenseVoice — so nothing here
//! produces a result.

use crate::long::LongState;
use crate::pause::Pause;

use super::chunk::RmsGate;

pub(in crate::mic) struct StreamDecode {
    pub(in crate::mic) last_text: String,
    pub(in crate::mic) last_raw: String,
    pub(in crate::mic) rms: RmsGate,
    pub(in crate::mic) pause: Pause,
    pub(in crate::mic) pause_precompute: bool,
    pub(in crate::mic) long: LongState,
    /// Newly arrived audio for this drain, reused across preview cycles.
    pub(in crate::mic) pause_pending: Vec<f32>,
    /// Utterance generation stamped by RecogMsg::Begin.
    pub(in crate::mic) gen: u64,
    /// Last time the streaming draft text was inspected.
    pub(in crate::mic) last_preview_at: Option<std::time::Instant>,
    /// True after this stream has accepted audio since the last reopen.
    pub(in crate::mic) stream_fed: bool,
    /// Long dictation: the finished sentences wait here across segments, and
    /// the whole text goes out as one Final when the speaker ends the turn.
    /// Only the start of a capture, Finish and Discard clear it.
    pub(in crate::mic) committed_final: String,
}

impl StreamDecode {
    pub(in crate::mic) fn new(long_dictation: bool, pause_precompute: bool) -> Self {
        Self {
            last_text: String::new(),
            last_raw: String::new(),
            rms: RmsGate::default(),
            pause: Pause::default(),
            pause_precompute,
            long: LongState::new(long_dictation),
            pause_pending: Vec::new(),
            gen: 0,
            last_preview_at: None,
            stream_fed: false,
            committed_final: String::new(),
        }
    }

    pub(in crate::mic) fn reset_utterance(&mut self) {
        self.last_text.clear();
        self.last_raw.clear();
        self.rms.reset();
        self.pause.reset();
        self.long.reset();
        self.pause_pending.clear();
        self.last_preview_at = None;
        self.stream_fed = false;
    }

    pub(in crate::mic) fn preview_text_due(&self, live_preview: bool) -> bool {
        if decode_needs_text(self, live_preview) {
            match self.last_preview_at {
                Some(at) => at.elapsed() >= crate::mic::PREVIEW_TEXT_INTERVAL,
                None => true,
            }
        } else {
            false
        }
    }

    pub(in crate::mic) fn push_pause_audio(&mut self, chunk: &[f32]) {
        if !self.pause_precompute || chunk.is_empty() {
            return;
        }
        self.pause_pending.extend_from_slice(chunk);
    }
}

fn decode_needs_text(decode: &StreamDecode, live_preview: bool) -> bool {
    live_preview || decode.pause_precompute || decode.long.enabled
}
