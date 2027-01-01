use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use super::decode::{feed_streaming_preview, publish_streaming_preview, reopen_stream};
use super::handle::handle_message;
use super::preview::{PreviewMsg, PreviewRx, Wake};
use super::stream::{open_stream, StreamDecode};
use super::{
    emit_event, polish_text, read_polish, refresh_polish, results_are_live, Event, SharedContext,
    SharedDictionary, SharedEmit, SharedPolish, PARTIAL_MIN_SECONDS,
};
use crate::abi::{OnlineRecognizer, OnlineStream};
use crate::audio::TARGET_RATE;
use crate::gate::Voiceprint;
use crate::pipeline::RecognitionParts;
use anyhow::Result;

/// Requests from the audio thread to the recognition thread. Inference never
/// runs on the audio thread, so microphone data keeps flowing while the
/// recognizer works. Partial previews travel on their own channel; the
/// recognition thread drains it and keeps only the newest snapshot.
pub(super) enum RecogMsg {
    /// Marks the utterance generation so a timed-out finish cannot emit later.
    Begin { gen: u64 },
    /// One VAD segment plus the voiceprint threshold to apply (first segments
    /// of a speech run use the strict value, close-following ones the relaxed
    /// continue threshold).
    Segment { samples: Vec<f32>, threshold: f32 },
    /// Capture ended: flush remaining work, optionally recognize the whole
    /// session buffer as a fallback, then acknowledge.
    Finish {
        fallback: Option<Vec<f32>>,
        gate_threshold: f32,
        done: Sender<()>,
    },
    /// Drop the current utterance and reopen the stream without a final.
    Discard { done: Sender<()> },
    Enroll {
        clips: Vec<Vec<f32>>,
        reply: Sender<std::result::Result<Voiceprint, String>>,
    },
}

/// Request sender that also wakes the recognition worker's condvar.
pub(in crate::mic) struct RecogTx {
    tx: Sender<RecogMsg>,
    wake: Arc<Wake>,
}

impl RecogTx {
    pub(in crate::mic) fn new(tx: Sender<RecogMsg>, wake: Arc<Wake>) -> Self {
        Self { tx, wake }
    }

    pub(in crate::mic) fn send(&self, message: RecogMsg) -> Result<(), mpsc::SendError<RecogMsg>> {
        let result = self.tx.send(message);
        self.wake.notify();
        result
    }
}

impl Drop for RecogTx {
    fn drop(&mut self) {
        self.wake.notify();
    }
}

/// What the recognition thread reads on every message: the loaded models, the
/// handles shared with the UI thread, and the per-session switches.
pub(in crate::mic) struct RecogContext {
    pub(in crate::mic) parts: RecognitionParts,
    pub(in crate::mic) streaming: Option<OnlineRecognizer>,
    pub(in crate::mic) dictionary: SharedDictionary,
    pub(in crate::mic) context_terms: SharedContext,
    pub(in crate::mic) voiceprint: Option<Voiceprint>,
    pub(in crate::mic) emit: SharedEmit,
    pub(in crate::mic) result_gen: Arc<AtomicU64>,
    pub(in crate::mic) live_preview: bool,
    pub(in crate::mic) long_dictation: bool,
    pub(in crate::mic) pause_precompute: bool,
}

/// Per-utterance state owned by the recognition thread.
pub(in crate::mic) struct RecogState {
    pub(in crate::mic) stream: Option<OnlineStream>,
    pub(in crate::mic) decode: StreamDecode,
    pub(in crate::mic) partial_shown: bool,
}

impl RecogState {
    pub(in crate::mic) fn new(
        stream: Option<OnlineStream>,
        long_dictation: bool,
        pause_precompute: bool,
    ) -> Self {
        Self {
            stream,
            decode: StreamDecode::new(long_dictation, pause_precompute),
            partial_shown: false,
        }
    }
}

pub(in crate::mic) fn recognition_worker(
    ctx: RecogContext,
    polish: SharedPolish,
    seg_rx: Receiver<RecogMsg>,
    partial_rx: PreviewRx,
) {
    let wake = partial_rx.wake();
    let initial_polish = read_polish(&polish);
    let mut polish_generation = polish.generation();
    let stream = match ctx.streaming.as_ref().map(|recognizer| {
        open_stream(
            recognizer,
            &ctx.dictionary,
            &ctx.context_terms,
            &initial_polish.letter_words,
            initial_polish.letter_hotwords,
        )
    }) {
        Some(Ok(stream)) => Some(stream),
        Some(Err(error)) => {
            emit_event(
                &ctx.emit,
                Event::Error(format!("无法创建 X-ASR 流：{error:#}")),
            );
            None
        }
        None => None,
    };
    let mut state = RecogState::new(stream, ctx.long_dictation, ctx.pause_precompute);
    let mut polish_now = initial_polish;

    loop {
        // Take the wake epoch before looking at either queue so a message
        // pushed while we drain is never missed before sleeping.
        let seen = wake.epoch();
        // A pending segment or finish always jumps ahead of preview
        // inference: once the capture ends, the finish must not wait behind
        // a preview whose result is about to be cleared anyway.
        refresh_polish(&polish, &mut polish_now, &mut polish_generation);
        match seg_rx.try_recv() {
            Ok(message) => {
                if !handle_message(message, &ctx, &polish_now, &mut state, &partial_rx) {
                    break;
                }
                continue;
            }
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }

        if state.stream.is_some() {
            if let Some(fed) = feed_streaming_preview(&ctx, &mut state, &partial_rx) {
                // Check for a queued final segment/finish before spending a
                // draft decode on audio whose preview is about to be cleared.
                match seg_rx.try_recv() {
                    Ok(message) => {
                        if !handle_message(message, &ctx, &polish_now, &mut state, &partial_rx) {
                            break;
                        }
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => break,
                    Err(TryRecvError::Empty) => {}
                }
                // A Reset that arrives while this stream still holds audio belongs
                // to the Segment/Finish handler. Consuming it here would reopen an
                // empty stream and drop the sentence that is about to be finalized.
                if !state.decode.stream_fed && partial_rx.take_reset() {
                    reopen_stream(
                        &mut state.stream,
                        ctx.streaming.as_ref(),
                        &ctx.dictionary,
                        &ctx.context_terms,
                        &polish_now.letter_words,
                        polish_now.letter_hotwords,
                    );
                    state.decode.reset_utterance();
                    clear_partial(&ctx.emit, &mut state.partial_shown);
                    continue;
                }
                if fed {
                    publish_streaming_preview(&ctx, &polish_now, &mut state);
                }
            }
        } else if ctx.live_preview {
            let dropped = partial_rx.take_dropped();
            if dropped > 0 {
                emit_event(
                    &ctx.emit,
                    Event::Status(format!("预览积压，丢掉了 {dropped} 块音频")),
                );
            }
            // Previews are best-effort: process only the newest snapshot.
            let mut latest_partial = None;
            while let Ok(message) = partial_rx.try_recv() {
                if let PreviewMsg::Snapshot(buffer) = message {
                    if let Some(previous) = latest_partial.replace(buffer) {
                        partial_rx.recycle_audio(previous);
                    }
                }
            }
            if let Some(buffer) = latest_partial {
                if buffer.len() < (PARTIAL_MIN_SECONDS * TARGET_RATE as f32) as usize {
                    partial_rx.recycle_audio(buffer);
                    continue;
                }
                let preview = ctx.parts.transcribe_buffer(&buffer, TARGET_RATE);
                partial_rx.recycle_audio(buffer);
                // A final segment or finish may have arrived while the preview
                // was decoding. Prefer that result and drop the stale draft.
                match seg_rx.try_recv() {
                    Ok(message) => {
                        if !handle_message(message, &ctx, &polish_now, &mut state, &partial_rx) {
                            break;
                        }
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => break,
                    Err(TryRecvError::Empty) => {}
                }
                if let Ok(raw) = preview {
                    let text = polish_text(&ctx.dictionary, &polish_now, &raw, false);
                    if !text.is_empty() && results_are_live(state.decode.gen, &ctx.result_gen) {
                        state.partial_shown = true;
                        emit_event(&ctx.emit, Event::Partial(text));
                    }
                }
            }
        }

        if wake.is_closed() {
            break;
        }
        // Streaming previews have a 100 ms text cadence, so wake periodically
        // while a stream is loaded to publish due drafts. Otherwise sleep
        // until the preview bus or request queue notifies us.
        let timeout = if state.stream.is_some() {
            Some(Duration::from_millis(100))
        } else {
            None
        };
        wake.wait(seen, timeout);
    }
}

pub(in crate::mic) fn clear_partial(emit: &SharedEmit, partial_shown: &mut bool) {
    if *partial_shown {
        emit_event(emit, Event::Partial(String::new()));
        *partial_shown = false;
    }
}
