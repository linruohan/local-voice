use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::Instant;

use anyhow::{bail, Result};

use crate::abi::Vad;
use crate::audio::{StreamResampler, TARGET_RATE};
use crate::capture::MicInput;
use crate::dsp::{HighPass, Params};
use crate::gate::GateThresholds;
use crate::pipeline::VAD_BUFFER_SECONDS;

use super::preview::{PreviewMsg, PreviewTx};
use super::recognize::RecogMsg;
use super::stream::{send_filtered_stream_audio, RmsGate, StreamChunker};
use super::tail::{
    chunk_rms, collect_tail, forward_segments, maybe_write_session_wav, short_utterance, TailArgs,
    TrimBuffer,
};
use super::{
    emit_event, wait_recog_done, Command, Event, SharedEmit, DISCARD_WAIT, FINISH_WAIT,
    IDLE_TIMEOUT, PARTIAL_GROW_SECONDS, PARTIAL_INTERVAL, PARTIAL_MIN_SECONDS,
    PARTIAL_WINDOW_SECONDS, PREVIEW_DECODE_SECONDS,
};

pub(super) struct CaptureArgs<'a> {
    pub(super) mic: &'a MicInput,
    pub(super) vad: &'a Vad,
    pub(super) seg_tx: &'a Sender<RecogMsg>,
    pub(super) partial_tx: &'a PreviewTx,
    pub(super) recording: &'a AtomicBool,
    pub(super) cancelled: &'a AtomicBool,
    pub(super) press_id: &'a AtomicU64,
    pub(super) result_gen: &'a AtomicU64,
    pub(super) started_id: u64,
    pub(super) commands: &'a Receiver<Command>,
    pub(super) emit: &'a SharedEmit,
    pub(super) strictness: GateThresholds,
    pub(super) use_vad: bool,
    pub(super) live_preview: bool,
    pub(super) streaming: bool,
    pub(super) speech_repair: bool,
    pub(super) auto_stop_silence_ms: u32,
    pub(super) short_hold_ms: u32,
    pub(super) tail_grace_ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CaptureFollowup {
    Continue,
    Unload,
    Exit,
}

pub(super) fn poll_capture_commands(
    commands: &Receiver<Command>,
    recording: &AtomicBool,
    cancelled: &AtomicBool,
    started_id: u64,
) -> CaptureFollowup {
    let mut followup = CaptureFollowup::Continue;
    loop {
        match commands.try_recv() {
            // A newer press already armed recording; leave that Start for the
            // worker after this capture winds down.
            Ok(Command::Start) | Ok(Command::Warmup) => {}
            Ok(Command::Stop(stopped_id)) => {
                if stopped_id == started_id {
                    recording.store(false, Ordering::Relaxed);
                }
            }
            Ok(Command::Cancel(stopped_id)) => {
                if stopped_id == started_id {
                    cancelled.store(true, Ordering::Relaxed);
                    recording.store(false, Ordering::Relaxed);
                }
            }
            Ok(Command::Unload) => {
                recording.store(false, Ordering::Relaxed);
                followup = CaptureFollowup::Unload;
            }
            Ok(Command::Enroll { reply, .. }) => {
                let _ = reply.send(Err("请先结束当前听写再生成声纹".to_string()));
            }
            Ok(Command::Exit) | Err(TryRecvError::Disconnected) => {
                recording.store(false, Ordering::Relaxed);
                return CaptureFollowup::Exit;
            }
            Err(TryRecvError::Empty) => return followup,
        }
    }
}

pub(super) fn capture(args: CaptureArgs<'_>) -> Result<CaptureFollowup> {
    let CaptureArgs {
        mic,
        vad,
        seg_tx,
        partial_tx,
        recording,
        cancelled,
        press_id,
        result_gen,
        started_id,
        commands,
        emit,
        strictness,
        use_vad,
        live_preview,
        streaming,
        speech_repair,
        auto_stop_silence_ms,
        short_hold_ms,
        tail_grace_ms,
    } = args;

    let mut resampler = StreamResampler::new(mic.sample_rate, TARGET_RATE);
    vad.reset();
    let mut stream_chunks = StreamChunker::new();
    let mut preview_hp = HighPass::new(TARGET_RATE, Params::default().high_pass_hz);
    let mut preview_buf = Vec::new();
    let started_gen = result_gen.load(Ordering::Relaxed);
    if seg_tx.send(RecogMsg::Begin { gen: started_gen }).is_err() {
        bail!("识别线程已退出");
    }
    if streaming {
        partial_tx.send(PreviewMsg::Reset);
    }

    let mut partial_buffer = TrimBuffer::new(PARTIAL_WINDOW_SECONDS);
    let mut session_audio = TrimBuffer::new(VAD_BUFFER_SECONDS);
    let mut raw = Vec::new();
    let mut chunk = Vec::new();
    let mut last_partial = Instant::now();
    let mut last_preview_len = 0usize;
    let mut speaking = false;
    let mut last_segment_end: Option<usize> = None;
    // Whether any VAD segment of this capture reached the recognizer. The
    // whole-session fallback only runs when nothing was forwarded, so the
    // same audio can never be transcribed twice (the old check on the
    // worker's emitted count raced with queued segments and produced
    // duplicated text).
    let mut forwarded_any = false;
    let mut followup = CaptureFollowup::Continue;
    let hold_started = Instant::now();
    let mut heard_speech = false;
    let mut quiet_ms: u32 = 0;
    let mut tail_quiet_ms: u32 = 0;
    let mut tail_peak = 0.0f32;
    let mut silence_peak = 0.0f32;
    let mut speech_gate = RmsGate::default();
    let mut auto_stopped = false;

    while recording.load(Ordering::Relaxed) && press_id.load(Ordering::Relaxed) == started_id {
        match poll_capture_commands(commands, recording, cancelled, started_id) {
            CaptureFollowup::Continue => {}
            other => {
                followup = other;
                break;
            }
        }
        if let Some(message) = mic.take_error() {
            // The stream is dead (device unplugged, driver reset). End this
            // capture with the audio collected so far; the next press picks
            // the current default device again.
            emit_event(emit, Event::Error(format!("麦克风流错误：{message}")));
            break;
        }
        let dropped = mic.take_dropped();
        if dropped > 0 {
            emit_event(
                emit,
                Event::Error(format!("麦克风缓冲已满，丢掉了 {dropped} 个采样")),
            );
        }

        mic.wait_drain_into(IDLE_TIMEOUT, &mut raw);
        if press_id.load(Ordering::Relaxed) != started_id {
            mic.unread(&mut raw);
            break;
        }

        resampler.push_into(&raw, &mut chunk);
        if !chunk.is_empty() {
            let was_speaking = speaking;
            if use_vad {
                vad.accept(&chunk);
                speaking = vad.detected();
            } else {
                speaking = true;
            }

            session_audio.push(&chunk);

            let tail_rms = chunk_rms(&chunk);
            tail_peak = tail_peak.max(tail_rms);
            let tail_active = if use_vad {
                speaking && tail_rms > 0.008_f32.max(tail_peak * 0.08)
            } else {
                tail_rms > 0.008_f32.max(tail_peak * 0.08)
            };
            if tail_active {
                tail_quiet_ms = 0;
            } else {
                let chunk_ms = (chunk.len() as u32 * 1000) / TARGET_RATE;
                tail_quiet_ms = tail_quiet_ms.saturating_add(chunk_ms);
            }

            if auto_stop_silence_ms > 0 {
                let chunk_ms = (chunk.len() as u32 * 1000) / TARGET_RATE;
                let voiced = if use_vad {
                    speaking
                } else {
                    speech_gate.observe(&chunk);
                    silence_peak = silence_peak.max(tail_rms);
                    speech_gate.allows_preview() && tail_rms > 0.008_f32.max(silence_peak * 0.08)
                };
                if voiced {
                    heard_speech = true;
                    quiet_ms = 0;
                } else {
                    quiet_ms = quiet_ms.saturating_add(chunk_ms);
                    if quiet_ms >= silence_stop_limit(auto_stop_silence_ms, heard_speech) {
                        auto_stopped = true;
                        emit_event(emit, Event::Status("静音后自动停止".to_string()));
                        break;
                    }
                }
            } else if speaking {
                heard_speech = true;
            }

            if streaming {
                send_filtered_stream_audio(
                    partial_tx,
                    &mut stream_chunks,
                    &mut preview_hp,
                    &chunk,
                    &mut preview_buf,
                );
            }

            if speaking {
                if !was_speaking {
                    partial_buffer.clear();
                    last_partial = Instant::now();
                    last_preview_len = 0;
                }
                partial_buffer.push(&chunk);
            }

            if use_vad && !speech_repair && !short_utterance(&session_audio) {
                if streaming && !vad.is_empty() {
                    if let Some(rest) = stream_chunks.flush() {
                        partial_tx.send(PreviewMsg::Audio(rest));
                    }
                }
                let forwarded = forward_segments(
                    vad,
                    seg_tx,
                    &mut last_segment_end,
                    strictness.continue_threshold,
                    strictness.threshold,
                )?;
                if forwarded && streaming {
                    stream_chunks.realign();
                    partial_tx.send(PreviewMsg::Reset);
                }
                forwarded_any |= forwarded;
            }
        }

        if live_preview
            && !streaming
            && speaking
            && last_partial.elapsed() >= PARTIAL_INTERVAL
            && partial_buffer.len() >= (PARTIAL_MIN_SECONDS * TARGET_RATE as f32) as usize
            && partial_buffer.len()
                >= last_preview_len + (PARTIAL_GROW_SECONDS * TARGET_RATE as f32) as usize
        {
            last_partial = Instant::now();
            last_preview_len = partial_buffer.len();
            let slice = partial_buffer.as_slice();
            let keep = (PREVIEW_DECODE_SECONDS * TARGET_RATE as f32) as usize;
            let start = slice.len().saturating_sub(keep);
            let mut snapshot = partial_tx.take_audio_buf(keep.min(slice.len()));
            snapshot.extend_from_slice(&slice[start..]);
            // The recognizer drains this channel and keeps only the newest
            // snapshot, so previews never pile up or block audio consumption.
            partial_tx.send(PreviewMsg::Snapshot(snapshot));
        }
    }

    if cancelled.load(Ordering::Relaxed) && press_id.load(Ordering::Relaxed) == started_id {
        let (done_tx, done_rx) = mpsc::channel::<()>();
        if seg_tx.send(RecogMsg::Discard { done: done_tx }).is_err() {
            bail!("识别线程已退出");
        }
        wait_recog_done(done_rx, DISCARD_WAIT, "取消识别", result_gen)?;
        vad.reset();
        return Ok(followup);
    }

    collect_tail(TailArgs {
        mic,
        resampler: &mut resampler,
        vad,
        partial_buffer: &mut partial_buffer,
        session_audio: &mut session_audio,
        raw: &mut raw,
        chunk: &mut chunk,
        use_vad,
        emit,
        press_id,
        started_id,
        cancelled,
        streaming,
        partial_tx,
        stream_chunks: &mut stream_chunks,
        preview_hp: &mut preview_hp,
        preview_buf: &mut preview_buf,
        held_for: hold_started.elapsed(),
        short_hold_ms,
        tail_grace_ms,
        force_drain: auto_stopped,
        already_quiet_ms: tail_quiet_ms,
    });
    maybe_write_session_wav(session_audio.as_slice());

    if cancelled.load(Ordering::Relaxed) && press_id.load(Ordering::Relaxed) == started_id {
        let (done_tx, done_rx) = mpsc::channel::<()>();
        if seg_tx.send(RecogMsg::Discard { done: done_tx }).is_err() {
            bail!("识别线程已退出");
        }
        wait_recog_done(done_rx, DISCARD_WAIT, "取消识别", result_gen)?;
        vad.reset();
        return Ok(followup);
    }

    // Short utterances (a single word) transcribe far better as one whole
    // clip, with their natural pauses, than as a VAD-trimmed fragment; the
    // whole-session fallback at Finish below handles those directly.
    if use_vad && !speech_repair && !short_utterance(&session_audio) {
        vad.flush();
        if streaming {
            if let Some(rest) = stream_chunks.flush() {
                partial_tx.send(PreviewMsg::Audio(rest));
            }
        }
        let forwarded = forward_segments(
            vad,
            seg_tx,
            &mut last_segment_end,
            strictness.continue_threshold,
            strictness.threshold,
        )?;
        if forwarded && streaming {
            stream_chunks.realign();
            partial_tx.send(PreviewMsg::Reset);
        }
        forwarded_any |= forwarded;
    }
    if streaming {
        if let Some(rest) = stream_chunks.flush() {
            partial_tx.send(PreviewMsg::Audio(rest));
        }
        partial_tx.send(PreviewMsg::Reset);
    }

    // When no segment was forwarded, fall back to recognizing the whole
    // session audio (up to the 30s window) in one pass.
    let fallback = if !forwarded_any {
        let audio = if session_audio.len() >= (TARGET_RATE as usize * 2 / 5) {
            session_audio.take_samples()
        } else {
            partial_buffer.take_samples()
        };
        if audio.len() >= (TARGET_RATE as usize / 4) {
            Some(audio)
        } else {
            None
        }
    } else {
        None
    };

    let (done_tx, done_rx) = mpsc::channel::<()>();
    if seg_tx
        .send(RecogMsg::Finish {
            fallback,
            gate_threshold: strictness.threshold,
            done: done_tx,
        })
        .is_err()
    {
        bail!("识别线程已退出");
    }
    // Wait for the recognizer to flush pending finals so they are emitted
    // before the Stopped event. A timeout is a hard failure: a late Final
    // must not land after Stopped or cross into the next press.
    wait_recog_done(done_rx, FINISH_WAIT, "定稿识别", result_gen)?;

    vad.reset();
    Ok(followup)
}

/// Silence needed before toggle auto-stop. No speech yet waits at least 3 s.
pub fn silence_stop_limit(threshold_ms: u32, heard_speech: bool) -> u32 {
    if heard_speech {
        threshold_ms
    } else {
        threshold_ms.max(3_000)
    }
}
