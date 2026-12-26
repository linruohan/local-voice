use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use super::decode::{drain_streaming_preview, reopen_stream};
use super::handle::handle_message;
use super::preview::{PreviewMsg, PreviewRx};
use super::stream::{open_stream, StreamDecode};
use super::{
    emit_event, polish_text, read_polish, refresh_polish, results_are_live, Event, SharedContext,
    SharedDictionary, SharedEmit, SharedPolish, PARTIAL_MIN_SECONDS,
};
use crate::abi::OnlineRecognizer;
use crate::audio::TARGET_RATE;
use crate::gate::Voiceprint;
use crate::pipeline::RecognitionParts;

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

pub(in crate::mic) fn recognition_worker(
    parts: RecognitionParts,
    streaming: Option<OnlineRecognizer>,
    dictionary: SharedDictionary,
    context_terms: SharedContext,
    polish: SharedPolish,
    live_preview: bool,
    long_dictation: bool,
    pause_precompute: bool,
    conservative_tail: bool,
    voiceprint: Option<Voiceprint>,
    emit: SharedEmit,
    seg_rx: Receiver<RecogMsg>,
    partial_rx: PreviewRx,
    result_gen: Arc<AtomicU64>,
) {
    let mut partial_shown = false;
    let initial_polish = read_polish(&polish);
    let mut stream = match streaming.as_ref().map(|recognizer| {
        open_stream(
            recognizer,
            &dictionary,
            &context_terms,
            &initial_polish.letter_words,
            initial_polish.letter_hotwords,
        )
    }) {
        Some(Ok(stream)) => Some(stream),
        Some(Err(error)) => {
            emit_event(&emit, Event::Error(format!("无法创建 X-ASR 流：{error:#}")));
            None
        }
        None => None,
    };
    let mut decode = StreamDecode::new(long_dictation, pause_precompute, conservative_tail);
    let mut polish_now = initial_polish;

    loop {
        // A pending segment or finish always jumps ahead of preview
        // inference: once the capture ends, the finish must not wait behind
        // a preview whose result is about to be cleared anyway.
        refresh_polish(&polish, &mut polish_now);
        match seg_rx.try_recv() {
            Ok(message) => {
                if !handle_message(
                    message,
                    &parts,
                    &dictionary,
                    &context_terms,
                    &polish_now,
                    voiceprint.as_ref(),
                    &emit,
                    &mut partial_shown,
                    &partial_rx,
                    &mut stream,
                    streaming.as_ref(),
                    &mut decode,
                    &result_gen,
                ) {
                    break;
                }
                continue;
            }
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }

        if stream.is_some() {
            if !drain_streaming_preview(
                &partial_rx,
                &mut stream,
                streaming.as_ref(),
                &dictionary,
                &context_terms,
                &polish_now,
                live_preview,
                &emit,
                &mut partial_shown,
                &mut decode,
                &result_gen,
            ) {
                // Channel closed.
            }
            match seg_rx.try_recv() {
                Ok(message) => {
                    if !handle_message(
                        message,
                        &parts,
                        &dictionary,
                        &context_terms,
                        &polish_now,
                        voiceprint.as_ref(),
                        &emit,
                        &mut partial_shown,
                        &partial_rx,
                        &mut stream,
                        streaming.as_ref(),
                        &mut decode,
                        &result_gen,
                    ) {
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
            if !decode.stream_fed && partial_rx.take_reset() {
                reopen_stream(
                    &mut stream,
                    streaming.as_ref(),
                    &dictionary,
                    &context_terms,
                    &polish_now.letter_words,
                    polish_now.letter_hotwords,
                );
                decode.reset_utterance();
                clear_partial(&emit, &mut partial_shown);
                continue;
            }
        } else if live_preview {
            let dropped = partial_rx.take_dropped();
            if dropped > 0 {
                emit_event(
                    &emit,
                    Event::Status(format!("预览积压，丢掉了 {dropped} 块音频")),
                );
            }
            // Previews are best-effort: process only the newest snapshot.
            let mut latest_partial = None;
            while let Ok(message) = partial_rx.try_recv() {
                if let PreviewMsg::Snapshot(buffer) = message {
                    latest_partial = Some(buffer);
                }
            }
            if let Some(buffer) = latest_partial {
                if buffer.len() < (PARTIAL_MIN_SECONDS * TARGET_RATE as f32) as usize {
                    continue;
                }
                let preview = parts.transcribe_buffer(&buffer, TARGET_RATE);
                // A final segment or finish may have arrived while the preview
                // was decoding. Prefer that result and drop the stale draft.
                match seg_rx.try_recv() {
                    Ok(message) => {
                        if !handle_message(
                            message,
                            &parts,
                            &dictionary,
                            &context_terms,
                            &polish_now,
                            voiceprint.as_ref(),
                            &emit,
                            &mut partial_shown,
                            &partial_rx,
                            &mut stream,
                            streaming.as_ref(),
                            &mut decode,
                            &result_gen,
                        ) {
                            break;
                        }
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => break,
                    Err(TryRecvError::Empty) => {}
                }
                if let Ok(raw) = preview {
                    let text = polish_text(&dictionary, &polish_now, &raw, false);
                    if !text.is_empty() && results_are_live(decode.gen, &result_gen) {
                        partial_shown = true;
                        emit_event(&emit, Event::Partial(text));
                    }
                }
            }
        }

        match seg_rx.recv_timeout(Duration::from_millis(if stream.is_some() {
            20
        } else {
            100
        })) {
            Ok(message) => {
                if !handle_message(
                    message,
                    &parts,
                    &dictionary,
                    &context_terms,
                    &polish_now,
                    voiceprint.as_ref(),
                    &emit,
                    &mut partial_shown,
                    &partial_rx,
                    &mut stream,
                    streaming.as_ref(),
                    &mut decode,
                    &result_gen,
                ) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

pub(in crate::mic) fn clear_partial(emit: &SharedEmit, partial_shown: &mut bool) {
    if *partial_shown {
        emit_event(emit, Event::Partial(String::new()));
        *partial_shown = false;
    }
}
