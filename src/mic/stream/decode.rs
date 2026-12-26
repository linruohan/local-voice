use crate::abi::OnlineStream;
use crate::audio::TARGET_RATE;
use crate::long::LongState;
use crate::pause::Pause;
use crate::rewrite::PolishOptions;

use crate::mic::preview::{PreviewMsg, PreviewRx};
use crate::mic::{
    finish_text, SharedDictionary, DECODER_SILENCE_CONSERVATIVE_SECONDS,
    DECODER_SILENCE_CREDIT_CAP_SECONDS, DECODER_SILENCE_ENDPOINT_SECONDS,
    DECODER_SILENCE_MIN_PAD_SECONDS, DECODER_SILENCE_SECONDS, DECODER_SILENCE_STABLE_SECONDS,
    DECODER_SILENCE_STEP_SECONDS, TRAILING_QUIET_RMS,
};

use super::chunk::RmsGate;

pub(in crate::mic) fn drain_stream_audio(
    partial_rx: &PreviewRx,
    stream: &OnlineStream,
    decode: &mut StreamDecode,
) {
    for chunk in take_audio_until_reset(partial_rx) {
        if !chunk.is_empty() {
            decode.note_audio(&chunk);
            decode.stream_fed = true;
            stream.accept(&chunk, TARGET_RATE as i32);
        }
        partial_rx.recycle_audio(chunk);
    }
    stream.decode_ready();
}

/// Consume preview audio up to the next utterance boundary. Audio after
/// `Reset` belongs to the following sentence and must stay queued.
/// The capture thread sends the segment before the Reset, so this wait
/// covers that short gap instead of finalizing on a half-closed queue.
pub(in crate::mic) fn take_audio_until_reset(partial_rx: &PreviewRx) -> Vec<Vec<f32>> {
    let mut chunks = Vec::new();
    let deadline = std::time::Instant::now() + crate::mic::RESET_WAIT;
    loop {
        let wait = deadline.saturating_duration_since(std::time::Instant::now());
        match partial_rx.recv_timeout(wait) {
            Ok(PreviewMsg::Audio(chunk)) => chunks.push(chunk),
            Ok(PreviewMsg::Reset) => break,
            Ok(PreviewMsg::Snapshot(_)) => {}
            Err(_) => break,
        }
        if wait.is_zero() {
            break;
        }
    }
    chunks
}

pub(in crate::mic) fn decoder_silence_budget(conservative_tail: bool, endpoint: bool) -> f32 {
    if conservative_tail {
        DECODER_SILENCE_CONSERVATIVE_SECONDS
    } else if endpoint {
        DECODER_SILENCE_ENDPOINT_SECONDS
    } else {
        DECODER_SILENCE_SECONDS
    }
}

pub(in crate::mic) fn decoder_silence_min(conservative_tail: bool, endpoint: bool) -> f32 {
    if conservative_tail {
        1.6
    } else if endpoint {
        0.8
    } else {
        1.2
    }
}

pub(in crate::mic) fn credited_tail_silence(seconds: f32) -> f32 {
    seconds.clamp(0.0, DECODER_SILENCE_CREDIT_CAP_SECONDS)
}

pub(in crate::mic) fn remaining_silence_budget(budget: f32, credited: f32) -> f32 {
    (budget - credited_tail_silence(credited)).max(DECODER_SILENCE_MIN_PAD_SECONDS)
}

pub(in crate::mic) fn silence_pad_ready(
    credited: f32,
    endpoint: bool,
    conservative_tail: bool,
    text: &str,
) -> bool {
    !conservative_tail
        && endpoint
        && credited + f32::EPSILON >= DECODER_SILENCE_MIN_PAD_SECONDS
        && !text.trim().is_empty()
}

pub(in crate::mic) fn silence_should_stop(
    fed: f32,
    stable_seconds: f32,
    endpoint: bool,
    conservative_tail: bool,
    credited: f32,
) -> bool {
    let min = remaining_silence_budget(decoder_silence_min(conservative_tail, endpoint), credited);
    fed + f32::EPSILON >= min
        && stable_seconds + f32::EPSILON >= DECODER_SILENCE_STABLE_SECONDS
        && (!conservative_tail || endpoint)
}

pub(in crate::mic) fn decode_stream_raw(
    stream: &OnlineStream,
    partial_rx: &PreviewRx,
    decode: &mut StreamDecode,
) -> String {
    drain_stream_audio(partial_rx, stream, decode);
    if !decode.stream_fed {
        return stream.text().trim().to_string();
    }
    let conservative_tail = decode.conservative_tail;
    let credited = decode.trailing_quiet_seconds();
    let endpoint = stream.is_endpoint();
    // Tail audio already supplied the right-context. When the decoder has
    // endpointed and the last stretch was quiet, finish without another pad.
    if silence_pad_ready(credited, endpoint, conservative_tail, &stream.text()) {
        stream.finish();
        return stream.text().trim().to_string();
    }
    let max = remaining_silence_budget(
        decoder_silence_budget(conservative_tail, endpoint),
        credited,
    );
    let step = vec![0.0f32; (DECODER_SILENCE_STEP_SECONDS * TARGET_RATE as f32) as usize];
    let mut fed = 0.0f32;
    let mut last = stream.text();
    let mut stable_seconds = 0.0f32;
    while fed + f32::EPSILON < max {
        stream.accept(&step, TARGET_RATE as i32);
        stream.decode_ready();
        let now = stream.text();
        fed += DECODER_SILENCE_STEP_SECONDS;
        if now == last {
            stable_seconds += DECODER_SILENCE_STEP_SECONDS;
        } else {
            stable_seconds = 0.0;
            last = now;
        }
        if silence_should_stop(
            fed,
            stable_seconds,
            stream.is_endpoint(),
            conservative_tail,
            credited,
        ) {
            break;
        }
    }
    stream.finish();
    stream.text().trim().to_string()
}

pub(in crate::mic) fn finalize_stream_text(
    stream: &OnlineStream,
    partial_rx: &PreviewRx,
    dictionary: &SharedDictionary,
    polish: &PolishOptions,
    decode: &mut StreamDecode,
) -> String {
    let tail = decode_stream_raw(stream, partial_rx, decode);
    let raw = decode.long.finish_raw(&tail);
    if raw == tail {
        if let Some(text) = decode.pause.take(&tail) {
            return text;
        }
    }
    finish_text(dictionary, polish, &raw)
}

pub(in crate::mic) struct StreamDecode {
    pub(in crate::mic) last_text: String,
    pub(in crate::mic) last_raw: String,
    pub(in crate::mic) rms: RmsGate,
    pub(in crate::mic) pause: Pause,
    pub(in crate::mic) pause_precompute: bool,
    pub(in crate::mic) conservative_tail: bool,
    pub(in crate::mic) long: LongState,
    /// Newly arrived audio for this drain, reused across preview cycles.
    pub(in crate::mic) pause_pending: Vec<f32>,
    /// Utterance generation stamped by RecogMsg::Begin.
    pub(in crate::mic) gen: u64,
    /// Trailing quiet already fed to the decoder, in samples at 16 kHz.
    pub(in crate::mic) trailing_quiet_samples: usize,
    /// Last time the streaming draft text was inspected.
    pub(in crate::mic) last_preview_at: Option<std::time::Instant>,
    /// True after this stream has accepted audio since the last reopen.
    pub(in crate::mic) stream_fed: bool,
}

impl StreamDecode {
    pub(in crate::mic) fn new(
        long_dictation: bool,
        pause_precompute: bool,
        conservative_tail: bool,
    ) -> Self {
        Self {
            last_text: String::new(),
            last_raw: String::new(),
            rms: RmsGate::default(),
            pause: Pause::default(),
            pause_precompute,
            conservative_tail,
            long: LongState::new(long_dictation),
            pause_pending: Vec::new(),
            gen: 0,
            trailing_quiet_samples: 0,
            last_preview_at: None,
            stream_fed: false,
        }
    }

    pub(in crate::mic) fn reset_utterance(&mut self) {
        self.last_text.clear();
        self.last_raw.clear();
        self.rms.reset();
        self.pause.reset();
        self.long.reset();
        self.pause_pending.clear();
        self.trailing_quiet_samples = 0;
        self.last_preview_at = None;
        self.stream_fed = false;
    }

    pub(in crate::mic) fn note_audio(&mut self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let energy = samples.iter().map(|value| value * value).sum::<f32>() / samples.len() as f32;
        if energy.sqrt() >= TRAILING_QUIET_RMS {
            self.trailing_quiet_samples = 0;
        } else {
            self.trailing_quiet_samples = self.trailing_quiet_samples.saturating_add(samples.len());
        }
    }

    pub(in crate::mic) fn trailing_quiet_seconds(&self) -> f32 {
        self.trailing_quiet_samples as f32 / TARGET_RATE as f32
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
