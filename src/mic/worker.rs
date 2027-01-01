use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use crate::capture::MicInput;
use crate::gate;

use super::chunk::ChunkPipeline;
use super::engine::{spawn_engine, LoadedEngine, Preroll};
use super::listen::{capture, CaptureArgs, CaptureFollowup};
use super::recognize::RecogMsg;
use super::{emit_event, read_polish, Command, Event, SessionConfig, SharedEmit, SharedPolish};

/// The handle bundle a session worker is started with.
pub(super) struct WorkerArgs {
    pub(super) config: SessionConfig,
    pub(super) commands: Receiver<Command>,
    pub(super) recording: Arc<AtomicBool>,
    pub(super) cancelled: Arc<AtomicBool>,
    pub(super) press_id: Arc<AtomicU64>,
    pub(super) result_gen: Arc<AtomicU64>,
    pub(super) polish: SharedPolish,
    pub(super) emit: SharedEmit,
}

pub(super) fn worker(args: WorkerArgs) {
    let WorkerArgs {
        config,
        commands,
        recording,
        cancelled,
        press_id,
        result_gen,
        polish,
        emit,
    } = args;
    let mut loaded: Option<LoadedEngine> = None;
    let mut mic: Option<MicInput> = None;
    let mut preroll = Preroll::new();
    let mut pipeline = ChunkPipeline::new();
    let mut raw = Vec::new();
    let mut chunk = Vec::new();

    loop {
        let warm = config.preroll_ms > 0 && loaded.is_some();
        if warm {
            if mic.as_ref().is_some_and(MicInput::has_error) {
                mic = None;
                preroll.clear();
            }
            if mic.is_none() {
                if let Ok(opened) = MicInput::open(config.device.as_deref()) {
                    mic = Some(opened);
                }
            }
            if let Some(input) = mic.as_ref() {
                preroll.refresh(input, config.preroll_ms);
            }
        } else {
            mic = None;
            preroll.clear();
        }

        let command = if warm && mic.is_some() {
            match commands.recv_timeout(Duration::from_millis(40)) {
                Ok(command) => command,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match commands.recv() {
                Ok(command) => command,
                Err(_) => break,
            }
        };
        match command {
            Command::Warmup => {
                if loaded.is_none() {
                    match spawn_engine(
                        &config,
                        Arc::clone(&polish),
                        &emit,
                        config.voiceprint.is_some(),
                        Arc::clone(&result_gen),
                    ) {
                        Ok(engine) => loaded = Some(engine),
                        Err(error) => {
                            emit_event(&emit, Event::Error(format!("{error:#}")));
                        }
                    }
                }
            }
            Command::Start => {
                let mut exit_worker = false;
                // Keep the stream open across a quick repress so the next
                // utterance does not lose its first syllable to WASAPI reopen.
                if let Some(input) = mic.as_ref() {
                    preroll.unread_to(input);
                }
                while recording.load(Ordering::Relaxed) {
                    let started_id = press_id.load(Ordering::Relaxed);
                    if mic.as_ref().is_some_and(MicInput::has_error) {
                        mic = None;
                    }
                    if mic.is_none() {
                        // Open the microphone before the models finish loading so the
                        // first words after an idle unload are not lost.
                        match MicInput::open(config.device.as_deref()) {
                            Ok(opened) => {
                                emit_event(
                                    &emit,
                                    Event::Status(format!(
                                        "正在监听：{}（{} Hz）",
                                        opened.label, opened.sample_rate
                                    )),
                                );
                                mic = Some(opened);
                            }
                            Err(error) => {
                                if press_id.load(Ordering::Relaxed) == started_id {
                                    recording.store(false, Ordering::Relaxed);
                                }
                                emit_event(&emit, Event::Error(format!("{error:#}")));
                                emit_event(&emit, Event::Stopped);
                                break;
                            }
                        }
                    }
                    if loaded.is_none() {
                        match spawn_engine(
                            &config,
                            Arc::clone(&polish),
                            &emit,
                            config.voiceprint.is_some(),
                            Arc::clone(&result_gen),
                        ) {
                            Ok(engine) => loaded = Some(engine),
                            Err(error) => {
                                mic = None;
                                if press_id.load(Ordering::Relaxed) == started_id {
                                    recording.store(false, Ordering::Relaxed);
                                }
                                emit_event(&emit, Event::Error(format!("{error:#}")));
                                emit_event(&emit, Event::Stopped);
                                break;
                            }
                        }
                    }
                    let Some(engine) = loaded.as_ref() else {
                        emit_event(&emit, Event::Error("模型尚未加载".to_string()));
                        emit_event(&emit, Event::Stopped);
                        break;
                    };
                    let Some(input) = mic.as_ref() else {
                        emit_event(&emit, Event::Error("麦克风尚未打开".to_string()));
                        emit_event(&emit, Event::Stopped);
                        break;
                    };
                    let result = capture(CaptureArgs {
                        mic: input,
                        vad: &engine.vad,
                        seg_tx: &engine.seg_tx,
                        partial_tx: &engine.partial_tx,
                        recording: &recording,
                        cancelled: &cancelled,
                        press_id: &press_id,
                        result_gen: &result_gen,
                        started_id,
                        commands: &commands,
                        emit: &emit,
                        strictness: config.strictness,
                        use_vad: config.use_vad,
                        live_preview: config.live_preview,
                        streaming: engine.streaming,
                        speech_repair: read_polish(&polish).speech_repair,
                        auto_stop_silence_ms: config.auto_stop_silence_ms,
                        short_hold_ms: config.short_hold_ms,
                        tail_grace_ms: config.tail_grace_ms,
                        pipeline: &mut pipeline,
                        raw: &mut raw,
                        chunk: &mut chunk,
                    });
                    if press_id.load(Ordering::Relaxed) == started_id {
                        recording.store(false, Ordering::Relaxed);
                    }
                    let followup = match result {
                        Ok(followup) => followup,
                        Err(error) => {
                            emit_event(&emit, Event::Error(format!("{error:#}")));
                            CaptureFollowup::Continue
                        }
                    };
                    if !recording.load(Ordering::Relaxed)
                        || followup != CaptureFollowup::Continue
                        || mic.as_ref().is_some_and(MicInput::has_error)
                    {
                        mic = None;
                    }
                    emit_event(&emit, Event::Stopped);
                    match followup {
                        CaptureFollowup::Continue => {
                            // A newer press may already have armed recording.
                            // Loop again instead of waiting for a Start that
                            // this capture might already have consumed.
                        }
                        CaptureFollowup::Unload => {
                            if let Some(engine) = loaded.take() {
                                engine.shutdown();
                                emit_event(&emit, Event::Status("模型已卸载".to_string()));
                            }
                            break;
                        }
                        CaptureFollowup::Exit => {
                            exit_worker = true;
                            break;
                        }
                    }
                }
                if config.preroll_ms == 0 || loaded.is_none() || exit_worker {
                    mic = None;
                    preroll.clear();
                }
                if exit_worker {
                    break;
                }
            }
            Command::Stop(stopped_id) => {
                if press_id.load(Ordering::Relaxed) == stopped_id {
                    recording.store(false, Ordering::Relaxed);
                }
            }
            Command::Cancel(stopped_id) => {
                if press_id.load(Ordering::Relaxed) == stopped_id {
                    cancelled.store(true, Ordering::Relaxed);
                    recording.store(false, Ordering::Relaxed);
                }
            }
            Command::Unload => {
                recording.store(false, Ordering::Relaxed);
                mic = None;
                preroll.clear();
                if let Some(engine) = loaded.take() {
                    engine.shutdown();
                    emit_event(&emit, Event::Status("模型已卸载".to_string()));
                }
            }
            Command::Enroll { clips, reply } => {
                if recording.load(Ordering::Relaxed) {
                    let _ = reply.send(Err("请先结束当前听写再生成声纹".to_string()));
                    continue;
                }
                mic = None;
                preroll.clear();
                let needs_reload = loaded
                    .as_ref()
                    .map(|engine| !engine.has_speaker)
                    .unwrap_or(true);
                if needs_reload {
                    if let Some(engine) = loaded.take() {
                        engine.shutdown();
                    }
                    // Enrollment builds a new print; it must not fail just
                    // because the previous voiceprint file is missing.
                    let mut enroll_config = config.clone();
                    enroll_config.voiceprint = None;
                    enroll_config.live_preview = false;
                    match spawn_engine(
                        &enroll_config,
                        Arc::clone(&polish),
                        &emit,
                        true,
                        Arc::clone(&result_gen),
                    ) {
                        Ok(engine) => loaded = Some(engine),
                        Err(error) => {
                            let _ = reply.send(Err(format!("{error:#}")));
                            continue;
                        }
                    }
                }
                let Some(engine) = loaded.as_ref() else {
                    let _ = reply.send(Err("模型尚未加载".to_string()));
                    continue;
                };
                let mut speech_clips = Vec::new();
                let mut failed = None;
                for (index, clip) in clips.iter().enumerate() {
                    if clip.is_empty() {
                        failed = Some(format!("第 {} 段是空的", index + 1));
                        break;
                    }
                    engine.vad.reset();
                    let joined = gate::join_speech(gate::extract_speech(&engine.vad, clip));
                    if joined.is_empty() {
                        failed = Some(format!("第 {} 段没有检测到语音", index + 1));
                        break;
                    }
                    speech_clips.push(joined);
                }
                if let Some(error) = failed {
                    let _ = reply.send(Err(error));
                    continue;
                }
                if engine
                    .seg_tx
                    .send(RecogMsg::Enroll {
                        clips: speech_clips,
                        reply: reply.clone(),
                    })
                    .is_err()
                {
                    let _ = reply.send(Err("识别线程已退出".to_string()));
                }
            }
            Command::Exit => break,
        }
    }

    drop(mic);
    if let Some(engine) = loaded.take() {
        engine.shutdown();
    }
    recording.store(false, Ordering::Relaxed);
}
