use std::sync::atomic::AtomicU64;
use std::sync::mpsc::TryRecvError;

use crate::abi::{OnlineRecognizer, OnlineStream};
use crate::audio::TARGET_RATE;
use crate::rewrite::PolishOptions;

use super::preview::{PreviewMsg, PreviewRx};
use super::recognize::clear_partial;
use super::stream::{open_stream, StreamDecode};
use super::voicegate::preview_raw_changed;
use super::{
    emit_event, finish_text, polish_text, results_are_live, Event, SharedContext, SharedDictionary,
    SharedEmit,
};

/// Feed the live X-ASR stream with draft audio and publish its text as a
/// preview. The streaming model is a draft only: the final text is
/// recognized again with SenseVoice from the same audio.
pub(in crate::mic) fn drain_streaming_preview(
    partial_rx: &PreviewRx,
    stream: &mut Option<OnlineStream>,
    recognizer: Option<&OnlineRecognizer>,
    dictionary: &SharedDictionary,
    context_terms: &SharedContext,
    polish: &PolishOptions,
    live_preview: bool,
    emit: &SharedEmit,
    partial_shown: &mut bool,
    decode: &mut StreamDecode,
    result_gen: &AtomicU64,
) -> bool {
    let mut fed = false;
    let dropped = partial_rx.take_dropped();
    if dropped > 0 {
        emit_event(
            emit,
            Event::Status(format!("预览积压，丢掉了 {dropped} 块音频")),
        );
    }
    loop {
        match partial_rx.try_recv() {
            Ok(PreviewMsg::Reset) => {
                // A VAD segment is queued before this Reset. Put the boundary
                // back so the segment handler can consume the queued audio
                // first; otherwise the next sentence's audio would be lost.
                partial_rx.push_front(PreviewMsg::Reset);
                break;
            }
            Ok(PreviewMsg::Audio(chunk)) => {
                if !chunk.is_empty() {
                    decode.rms.observe(&chunk);
                    decode.long.observe(&chunk);
                    decode.push_pause_audio(&chunk);
                    if let Some(stream) = stream.as_ref() {
                        stream.accept(&chunk, TARGET_RATE as i32);
                        decode.stream_fed = true;
                        fed = true;
                    }
                }
                partial_rx.recycle_audio(chunk);
            }
            Ok(PreviewMsg::Snapshot(_)) => {}
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => return false,
        }
    }
    if fed {
        let Some(current) = stream.as_ref() else {
            return true;
        };
        current.decode_ready();
        if !decode.preview_text_due(live_preview) {
            return true;
        }
        decode.last_preview_at = Some(std::time::Instant::now());
        let raw = current.text().trim().to_string();
        if decode.pause_precompute {
            let changed = raw != decode.last_raw;
            decode
                .pause
                .observe(&decode.pause_pending, changed, &raw, false, || {
                    finish_text(dictionary, polish, &raw)
                });
            decode.pause_pending.clear();
        }
        let raw_unchanged = !preview_raw_changed(&raw, &decode.last_raw);
        decode.last_raw = raw.clone();
        if decode.long.should_split(&raw, current.is_endpoint()) {
            decode.long.commit(&raw);
            decode.pause.reset();
            decode.last_raw.clear();
            reopen_stream(
                stream,
                recognizer,
                dictionary,
                context_terms,
                &polish.letter_words,
                polish.letter_hotwords,
            );
        }
        if raw_unchanged && decode.last_raw == raw {
            return true;
        }
        let preview_raw = decode.long.finish_raw(&decode.last_raw);
        let text = polish_text(dictionary, polish, preview_raw.trim(), false);
        if text != decode.last_text {
            decode.last_text = text.clone();
            if !live_preview {
                // Live drafts are off; the audio still feeds the stream only
                // so the preview bookkeeping stays ready if they turn on.
            } else if !decode.rms.allows_preview() {
                // Quiet audio still feeds the stream; the draft waits for speech.
            } else if text.is_empty() {
                clear_partial(emit, partial_shown);
            } else if results_are_live(decode.gen, result_gen) {
                *partial_shown = true;
                emit_event(emit, Event::Partial(text));
            }
        }
    }
    true
}

pub(in crate::mic) fn reopen_stream(
    stream: &mut Option<OnlineStream>,
    recognizer: Option<&OnlineRecognizer>,
    dictionary: &SharedDictionary,
    context_terms: &SharedContext,
    extra: &[String],
    letter_hotwords: bool,
) {
    let Some(recognizer) = recognizer else {
        *stream = None;
        return;
    };
    match open_stream(
        recognizer,
        dictionary,
        context_terms,
        extra,
        letter_hotwords,
    ) {
        Ok(next) => *stream = Some(next),
        Err(_) => {
            if let Some(current) = stream.as_ref() {
                current.reset();
            }
        }
    }
}
