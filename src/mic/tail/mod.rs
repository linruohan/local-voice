use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use std::time::{Duration, Instant};

use anyhow::{bail, Result};

use crate::abi::Vad;
use crate::audio::{StreamResampler, TARGET_RATE};
use crate::capture::MicInput;

use super::chunk::{ChunkPipeline, PartialMode};
use super::preview::PreviewTx;
use super::recognize::{RecogMsg, RecogTx};
use super::{
    emit_event, Event, SharedEmit, CONTINUE_GAP_SAMPLES, LONG_TAIL_LIMIT, SHORT_HOLD,
    SHORT_TAIL_LIMIT, TAIL_DRAIN_MS, TAIL_QUIET_MS, TAIL_STEP,
};

/// How long to keep reading after release. A hold that already ended in quiet
/// only drains leftover device frames; new speech during that drain falls
/// back to the normal tail window.
pub(in crate::mic) fn tail_capture_limit(
    short: bool,
    short_tail: Duration,
    already_quiet_ms: u32,
    force_drain: bool,
) -> Duration {
    if force_drain {
        LONG_TAIL_LIMIT
    } else if already_quiet_ms >= TAIL_QUIET_MS {
        Duration::from_millis(u64::from(TAIL_DRAIN_MS))
    } else if short {
        short_tail.max(LONG_TAIL_LIMIT)
    } else {
        LONG_TAIL_LIMIT
    }
}

pub(super) struct TailArgs<'a> {
    pub(super) mic: &'a MicInput,
    pub(super) resampler: &'a mut StreamResampler,
    pub(super) vad: &'a Vad,
    pub(super) raw: &'a mut Vec<f32>,
    pub(super) chunk: &'a mut Vec<f32>,
    pub(super) use_vad: bool,
    pub(super) emit: &'a SharedEmit,
    pub(super) press_id: &'a AtomicU64,
    pub(super) started_id: u64,
    pub(super) cancelled: &'a AtomicBool,
    pub(super) streaming: bool,
    pub(super) partial_tx: &'a PreviewTx,
    pub(super) pipeline: &'a mut ChunkPipeline,
    pub(super) held_for: Duration,
    pub(super) short_hold_ms: u32,
    pub(super) tail_grace_ms: u32,
    pub(super) force_drain: bool,
    pub(super) already_quiet_ms: u32,
    pub(super) keep_session: bool,
    pub(super) keep_partial: bool,
}

/// Keep reading the microphone briefly after release so the last syllable is
/// not cut off; silence ends the wait early, audio extends it a little.
pub(super) fn collect_tail(args: TailArgs<'_>) {
    let TailArgs {
        mic,
        resampler,
        vad,
        raw,
        chunk,
        use_vad,
        emit,
        press_id,
        started_id,
        cancelled,
        streaming,
        partial_tx,
        pipeline,
        held_for,
        short_hold_ms,
        tail_grace_ms,
        force_drain,
        already_quiet_ms,
        keep_session,
        keep_partial,
    } = args;
    let short_hold = if short_hold_ms == 0 {
        SHORT_HOLD
    } else {
        Duration::from_millis(short_hold_ms as u64)
    };
    let short_tail = if tail_grace_ms == 0 {
        SHORT_TAIL_LIMIT
    } else {
        Duration::from_millis(tail_grace_ms as u64)
    };
    let short = !force_drain && short_hold_ms > 0 && held_for < short_hold;
    let mut drain_only = !force_drain && already_quiet_ms >= TAIL_QUIET_MS;
    let tail_limit = tail_capture_limit(short, short_tail, already_quiet_ms, force_drain);
    if short && !drain_only {
        emit_event(emit, Event::Status("松手太快，正在补录尾音".to_string()));
    }
    let mut hard_deadline = Instant::now() + tail_limit;
    let mut quiet_ms = already_quiet_ms;
    let mut peak = 0.0f32;
    let partial_mode = if keep_partial {
        PartialMode::All
    } else {
        PartialMode::Skip
    };
    while Instant::now() < hard_deadline && press_id.load(Ordering::Relaxed) == started_id {
        if cancelled.load(Ordering::Relaxed) {
            break;
        }
        if mic.take_error().is_some() {
            break;
        }
        let dropped = mic.take_dropped();
        if dropped > 0 {
            emit_event(
                emit,
                Event::Error(format!("麦克风缓冲已满，丢掉了 {dropped} 个采样")),
            );
        }
        mic.wait_drain_into(TAIL_STEP, raw);
        // A newer press may have started while this wait was blocked. Leave
        // those samples for the next capture instead of folding them into the
        // utterance that just ended.
        if press_id.load(Ordering::Relaxed) != started_id {
            mic.unread(raw);
            break;
        }
        if raw.is_empty() {
            break;
        }
        resampler.push_into(raw, chunk);
        if chunk.is_empty() {
            continue;
        }
        let stats = pipeline.ingest(chunk, vad, use_vad, false, keep_session, &mut peak);
        pipeline.publish(chunk, streaming, partial_tx, partial_mode, false, false);
        if stats.active {
            quiet_ms = 0;
            if drain_only {
                // Speech resumed after a quiet release; keep the normal tail.
                drain_only = false;
                let resume_limit = if short {
                    short_tail.max(LONG_TAIL_LIMIT)
                } else {
                    LONG_TAIL_LIMIT
                };
                hard_deadline = Instant::now() + resume_limit;
                if short {
                    emit_event(emit, Event::Status("松手太快，正在补录尾音".to_string()));
                }
            }
        } else {
            // Once the audio goes quiet the tail ends, so a normal release
            // adds a short pause instead of a fixed multi-hundred-ms wait.
            quiet_ms += stats.chunk_ms;
            // A release that was already quiet still drains leftover frames
            // until the short deadline; otherwise stop once quiet is long enough.
            if !drain_only && quiet_ms >= TAIL_QUIET_MS {
                break;
            }
        }
    }

    if cancelled.load(Ordering::Relaxed) {
        return;
    }
    resampler.flush_into(chunk);
    if !chunk.is_empty() {
        pipeline.ingest(chunk, vad, use_vad, false, keep_session, &mut peak);
        pipeline.publish(chunk, streaming, partial_tx, partial_mode, false, false);
    }
    if streaming {
        pipeline.flush_stream(partial_tx);
    }
}

mod buffer;
pub(in crate::mic) use buffer::{chunk_rms, maybe_write_session_wav, short_utterance, TrimBuffer};

pub(super) fn forward_segments(
    vad: &Vad,
    seg_tx: &RecogTx,
    last_segment_end: &mut Option<usize>,
    continue_threshold: f32,
    threshold: f32,
) -> Result<bool> {
    let mut sent = false;
    while !vad.is_empty() {
        let Some(segment) = vad.front() else {
            break;
        };
        vad.pop();

        if segment.samples.len() < (TARGET_RATE as usize / 4) {
            continue;
        }

        let start = segment.start.max(0) as usize;
        let continuous = last_segment_end
            .map(|end| start <= end + CONTINUE_GAP_SAMPLES)
            .unwrap_or(false);
        let gate = if continuous {
            continue_threshold
        } else {
            threshold
        };
        *last_segment_end = Some(start + segment.samples.len());

        if seg_tx
            .send(RecogMsg::Segment {
                samples: segment.samples,
                threshold: gate,
            })
            .is_err()
        {
            bail!("识别线程已退出");
        }
        sent = true;
    }
    Ok(sent)
}
