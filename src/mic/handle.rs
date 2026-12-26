use std::sync::atomic::AtomicU64;

use crate::abi::{OnlineRecognizer, OnlineStream};
use crate::audio::TARGET_RATE;
use crate::gate::{self, Voiceprint};
use crate::pipeline::RecognitionParts;
use crate::rewrite::PolishOptions;

use super::decode::reopen_stream;
use super::preview::{PreviewMsg, PreviewRx};
use super::recognize::{clear_partial, RecogMsg};
use super::stream::StreamDecode;
use super::voicegate::gate_allows;
use super::{
    emit_event, finish_text, results_are_live, Event, SharedContext, SharedDictionary, SharedEmit,
};

/// Handle one queued recognition request. Returns false when the worker should
/// stop (the recognizer failed).
///
/// Every final sentence is recognized with SenseVoice from its own audio
/// segment (the streaming model only draws the live draft), so the text the
/// user gets is the same as a file made of the same audio.
pub(in crate::mic) fn handle_message(
    message: RecogMsg,
    parts: &RecognitionParts,
    dictionary: &SharedDictionary,
    context_terms: &SharedContext,
    polish: &PolishOptions,
    voiceprint: Option<&Voiceprint>,
    emit: &SharedEmit,
    partial_shown: &mut bool,
    partial_rx: &PreviewRx,
    stream: &mut Option<OnlineStream>,
    recognizer: Option<&OnlineRecognizer>,
    decode: &mut StreamDecode,
    result_gen: &AtomicU64,
) -> bool {
    match message {
        RecogMsg::Begin { gen } => {
            decode.gen = gen;
            decode.committed_final.clear();
            true
        }
        RecogMsg::Segment { samples, threshold } => {
            if samples.len() < (TARGET_RATE as usize / 4) {
                return true;
            }
            if !gate_allows(parts, voiceprint, threshold, &samples, emit) {
                emit_event(emit, Event::Status("声纹不匹配，已忽略这段".to_string()));
                clear_partial(emit, partial_shown);
                if recognizer.is_some() {
                    discard_preview_until_reset(partial_rx);
                }
                reopen_stream(
                    stream,
                    recognizer,
                    dictionary,
                    context_terms,
                    &polish.letter_words,
                    polish.letter_hotwords,
                );
                decode.reset_utterance();
                return true;
            }
            let text = match parts.transcribe_buffer(&samples, TARGET_RATE) {
                Ok(raw) => finish_text(dictionary, polish, &raw),
                Err(error) => {
                    if results_are_live(decode.gen, result_gen) {
                        emit_event(emit, Event::Error(format!("{error:#}")));
                    }
                    return false;
                }
            };
            // The draft audio of this sentence ends at its Reset; anything
            // after it is the next sentence's and stays queued. Only the
            // streaming draft sends audio and Reset messages.
            if recognizer.is_some() {
                discard_preview_until_reset(partial_rx);
            }
            clear_partial(emit, partial_shown);
            reopen_stream(
                stream,
                recognizer,
                dictionary,
                context_terms,
                &polish.letter_words,
                polish.letter_hotwords,
            );
            decode.reset_utterance();
            if !text.is_empty() && results_are_live(decode.gen, result_gen) {
                if decode.long.enabled {
                    // Long dictation holds every sentence back for one Final.
                    crate::long::append_segment(&mut decode.committed_final, &text);
                } else {
                    emit_event(emit, Event::Final(text));
                }
            }
            true
        }
        RecogMsg::Finish {
            fallback,
            gate_threshold,
            done,
        } => {
            if let Some(audio) = fallback {
                if !gate_allows(parts, voiceprint, gate_threshold, &audio, emit) {
                    if results_are_live(decode.gen, result_gen) {
                        emit_event(emit, Event::Status("声纹不匹配，已忽略这段".to_string()));
                        clear_partial(emit, partial_shown);
                    }
                } else {
                    match parts.transcribe_buffer(&audio, TARGET_RATE) {
                        Ok(raw) => {
                            let text = finish_text(dictionary, polish, &raw);
                            if !text.is_empty() && results_are_live(decode.gen, result_gen) {
                                clear_partial(emit, partial_shown);
                                if decode.long.enabled {
                                    crate::long::append_segment(&mut decode.committed_final, &text);
                                } else {
                                    emit_event(emit, Event::Final(text));
                                }
                            }
                        }
                        Err(error) => {
                            if results_are_live(decode.gen, result_gen) {
                                emit_event(emit, Event::Error(format!("{error:#}")));
                            }
                        }
                    }
                }
            }
            // Long dictation releases everything collected as one Final.
            if decode.long.enabled && !decode.committed_final.is_empty() {
                let text = std::mem::take(&mut decode.committed_final);
                if results_are_live(decode.gen, result_gen) {
                    clear_partial(emit, partial_shown);
                    emit_event(emit, Event::Final(text));
                }
            }
            // Any preview snapshot still queued predates the finish; drop it
            // so a stale preview cannot resurrect after the final text.
            drain_preview_queue(partial_rx);
            reopen_stream(
                stream,
                recognizer,
                dictionary,
                context_terms,
                &polish.letter_words,
                polish.letter_hotwords,
            );
            decode.reset_utterance();
            decode.committed_final.clear();
            clear_partial(emit, partial_shown);
            let _ = done.send(());
            true
        }
        RecogMsg::Discard { done } => {
            drain_preview_queue(partial_rx);
            reopen_stream(
                stream,
                recognizer,
                dictionary,
                context_terms,
                &polish.letter_words,
                polish.letter_hotwords,
            );
            decode.reset_utterance();
            decode.committed_final.clear();
            clear_partial(emit, partial_shown);
            let _ = done.send(());
            true
        }
        RecogMsg::Enroll { clips, reply } => {
            let Some(extractor) = &parts.extractor else {
                let _ = reply.send(Err("声纹模型未加载".to_string()));
                return true;
            };
            match gate::build_enrollment(extractor, &clips, TARGET_RATE) {
                Ok(print) => {
                    let _ = reply.send(Ok(print));
                }
                Err(error) => {
                    let _ = reply.send(Err(format!("{error:#}")));
                }
            }
            true
        }
    }
}

/// Drop the draft audio queued for the sentence that just ended, stopping at
/// its Reset boundary so the next sentence's audio stays queued. Never
/// waits: a Reset that has not arrived yet is left for the preview drain,
/// which consumes it before the next sentence's audio.
pub(in crate::mic) fn discard_preview_until_reset(partial_rx: &PreviewRx) {
    while let Ok(message) = partial_rx.try_recv() {
        match message {
            PreviewMsg::Audio(chunk) => partial_rx.recycle_audio(chunk),
            PreviewMsg::Reset => break,
            PreviewMsg::Snapshot(_) => {}
        }
    }
}

fn drain_preview_queue(partial_rx: &PreviewRx) {
    while let Ok(message) = partial_rx.try_recv() {
        if let PreviewMsg::Audio(chunk) = message {
            partial_rx.recycle_audio(chunk);
        }
    }
}
