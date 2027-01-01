use std::sync::atomic::AtomicU64;
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;

use anyhow::{Context, Result};

use crate::abi::{OnlineModel, OnlineRecognizer, Vad};
use crate::capture::MicInput;
use crate::gate::Voiceprint;
use crate::models::{AsrModel, Store};
use crate::pipeline::{Engine, EngineOptions, RecognitionParts};

use super::preview::{PreviewBus, PreviewTx, Wake};
use super::recognize::{recognition_worker, RecogContext, RecogMsg, RecogTx};
use super::{emit_event, Event, SessionConfig, SharedEmit, SharedPolish};

pub(in crate::mic) struct LoadedEngine {
    pub(in crate::mic) vad: Vad,
    pub(in crate::mic) seg_tx: RecogTx,
    pub(in crate::mic) partial_tx: PreviewTx,
    recog: Option<JoinHandle<()>>,
    pub(in crate::mic) has_speaker: bool,
    pub(in crate::mic) streaming: bool,
}

impl LoadedEngine {
    pub(in crate::mic) fn shutdown(mut self) {
        drop(self.seg_tx);
        self.partial_tx.close();
        if let Some(handle) = self.recog.take() {
            let _ = handle.join();
        }
    }
}

pub(in crate::mic) fn spawn_engine(
    config: &SessionConfig,
    polish: SharedPolish,
    emit: &SharedEmit,
    need_speaker: bool,
    result_gen: Arc<AtomicU64>,
) -> Result<LoadedEngine> {
    emit_event(emit, Event::Status("正在加载模型…".to_string()));
    // One Store migration before loading; the streaming recognizer is then
    // created on a background thread while the final model, VAD and speaker
    // load on this thread. Both share the already-loaded sherpa runtime.
    let store = Store::with_models_dir(config.home.clone(), config.models_dir.clone());
    let (streaming, loaded) = std::thread::scope(|scope| {
        let stream_handle = if config.streaming {
            Some(scope.spawn(|| load_streaming_with_store(config, &store, emit)))
        } else {
            None
        };
        let loaded = load_engine_with_store(config, &store, need_speaker, true);
        let streaming = stream_handle
            .map(|handle| match handle.join() {
                Ok(loaded) => loaded,
                Err(_) => {
                    emit_event(
                        emit,
                        Event::Status("X-ASR 流式模型加载失败：加载线程异常退出".to_string()),
                    );
                    None
                }
            })
            .unwrap_or(None);
        (streaming, loaded)
    });
    // The streaming model only draws live drafts (and feeds long-dictation
    // splits / pause precompute); SenseVoice always recognizes the final
    // text, in either mode. `config.streaming` is already false when nothing
    // reads drafts, so the model is not loaded at all then. Without X-ASR
    // the drafts fall back to SenseVoice previews.
    if config.streaming && streaming.is_none() {
        emit_event(
            emit,
            Event::Status("X-ASR 流式模型不可用，草稿改用 SenseVoice".to_string()),
        );
    }
    let streaming_on = streaming.is_some();
    let LoadedParts {
        parts,
        vad,
        voiceprint,
        version,
        asr_model: loaded_asr,
    } = loaded?;
    let requested = AsrModel::from_id(&config.asr_model);
    if let Some(model) = loaded_asr {
        if model != requested {
            emit_event(
                emit,
                Event::Status(format!(
                    "定稿模型 {} 已关闭或不可用，自动回退到 {}",
                    requested.label(),
                    model.label()
                )),
            );
        }
    }
    let (raw_seg_tx, seg_rx) = mpsc::channel::<RecogMsg>();
    let wake = Wake::new();
    let seg_tx = RecogTx::new(raw_seg_tx, Arc::clone(&wake));
    let (partial_tx, partial_rx) = PreviewBus::pair_with_wake(wake);
    let recog_ctx = RecogContext {
        parts,
        streaming,
        dictionary: Arc::clone(&config.dictionary),
        context_terms: Arc::clone(&config.context_terms),
        voiceprint,
        emit: Arc::clone(emit),
        result_gen,
        live_preview: config.live_preview,
        long_dictation: config.long_dictation,
        pause_precompute: config.pause_precompute,
    };
    let recog = std::thread::Builder::new()
        .name("local-voice-recognize".to_string())
        .spawn(move || recognition_worker(recog_ctx, polish, seg_rx, partial_rx))
        .context("无法启动识别线程")?;
    emit_event(emit, Event::Ready);
    if let Some(version) = version {
        emit_event(emit, Event::Version(version));
    }
    Ok(LoadedEngine {
        vad,
        seg_tx,
        partial_tx,
        recog: Some(recog),
        has_speaker: need_speaker,
        streaming: streaming_on,
    })
}

#[allow(dead_code)]
pub(in crate::mic) fn load_streaming(
    config: &SessionConfig,
    emit: &SharedEmit,
) -> Option<OnlineRecognizer> {
    let store = Store::with_models_dir(config.home.clone(), config.models_dir.clone());
    load_streaming_with_store(config, &store, emit)
}

fn load_streaming_with_store(
    config: &SessionConfig,
    store: &Store,
    emit: &SharedEmit,
) -> Option<OnlineRecognizer> {
    if !store.ready_for_streaming() {
        return None;
    }
    let loaded = (|| -> Result<OnlineRecognizer> {
        let lib_dir = crate::abi::resolve_lib_dir(config.lib_dir.as_deref())?;
        let sherpa = crate::abi::Sherpa::shared(&lib_dir)?;
        let vocab = store.ensure_bpe_vocab().ok().flatten();
        let encoder = store.require(crate::models::Role::StreamEncoder)?;
        let decoder = store.require(crate::models::Role::StreamDecoder)?;
        let joiner = store.require(crate::models::Role::StreamJoiner)?;
        let tokens = store.require(crate::models::Role::StreamTokens)?;
        let threads = config.threads.max(1);
        let model = OnlineModel {
            encoder: &encoder,
            decoder: &decoder,
            joiner: &joiner,
            tokens: &tokens,
        };
        match OnlineRecognizer::with_hotwords(
            &sherpa,
            &model,
            threads,
            vocab.as_deref(),
            config.hotword_score,
        ) {
            Ok(recognizer) => Ok(recognizer),
            Err(error) if vocab.is_some() => {
                emit_event(
                    emit,
                    Event::Status(format!("热词解码不可用，改用普通流式识别：{error:#}")),
                );
                OnlineRecognizer::new(&sherpa, &model, threads)
            }
            Err(error) => Err(error),
        }
    })();
    match loaded {
        Ok(recognizer) => Some(recognizer),
        Err(error) => {
            emit_event(
                emit,
                Event::Status(format!("X-ASR 流式模型加载失败：{error:#}")),
            );
            None
        }
    }
}

/// Audio kept from just before the key press so the first syllable is not
/// lost to the device-open latency. While the engine is warm the worker polls
/// the microphone every 40 ms; samples that fall out of the window are only
/// compacted once a full second of dead audio has piled up (like
/// `TrimBuffer`), and the drain scratch is reused between polls.
pub(in crate::mic) struct Preroll {
    samples: Vec<f32>,
    /// Samples logically dropped from the front but not yet compacted away.
    dropped: usize,
    scratch: Vec<f32>,
}

impl Preroll {
    /// Compact once at least this much dead prefix has accumulated.
    const COMPACT_SAMPLES: usize = 16_000;

    pub(in crate::mic) fn new() -> Self {
        Self {
            samples: Vec::new(),
            dropped: 0,
            scratch: Vec::new(),
        }
    }

    pub(in crate::mic) fn clear(&mut self) {
        self.samples.clear();
        self.dropped = 0;
    }

    pub(in crate::mic) fn len(&self) -> usize {
        self.samples.len() - self.dropped
    }

    pub(in crate::mic) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[cfg(test)]
    pub(in crate::mic) fn as_slice(&self) -> &[f32] {
        &self.samples[self.dropped..]
    }

    /// Drain the microphone into the window, keeping the newest `preroll_ms`.
    pub(in crate::mic) fn refresh(&mut self, mic: &MicInput, preroll_ms: u32) {
        if mic.take_dropped() > 0 {
            self.clear();
            return;
        }
        let keep = (mic.sample_rate as u64 * preroll_ms as u64 / 1_000) as usize;
        let mut scratch = std::mem::take(&mut self.scratch);
        mic.drain_into(&mut scratch);
        self.push(&scratch, keep);
        self.scratch = scratch;
    }

    pub(in crate::mic) fn push(&mut self, chunk: &[f32], keep: usize) {
        if chunk.is_empty() {
            return;
        }
        self.samples.extend_from_slice(chunk);
        let logical = self.samples.len() - self.dropped;
        if logical > keep {
            self.dropped += logical - keep;
            if self.dropped >= Self::COMPACT_SAMPLES {
                self.samples.drain(..self.dropped);
                self.dropped = 0;
            }
        }
    }

    /// Hand the window back to the microphone so the next capture reads it
    /// before the ring.
    pub(in crate::mic) fn unread_to(&mut self, mic: &MicInput) {
        if self.is_empty() {
            return;
        }
        if self.dropped > 0 {
            self.samples.drain(..self.dropped);
            self.dropped = 0;
        }
        mic.unread(&mut self.samples);
    }
}

/// What `load_engine` brings up: the recognition side, the VAD, the
/// voiceprint and the runtime details the caller reports on.
pub(in crate::mic) struct LoadedParts {
    pub(in crate::mic) parts: RecognitionParts,
    pub(in crate::mic) vad: Vad,
    pub(in crate::mic) voiceprint: Option<Voiceprint>,
    pub(in crate::mic) version: Option<String>,
    pub(in crate::mic) asr_model: Option<AsrModel>,
}

#[allow(dead_code)]
pub(in crate::mic) fn load_engine(
    config: &SessionConfig,
    need_speaker: bool,
    need_asr: bool,
) -> Result<LoadedParts> {
    let store = Store::with_models_dir(config.home.clone(), config.models_dir.clone());
    load_engine_with_store(config, &store, need_speaker, need_asr)
}

fn load_engine_with_store(
    config: &SessionConfig,
    store: &Store,
    need_speaker: bool,
    need_asr: bool,
) -> Result<LoadedParts> {
    let voiceprint = match &config.voiceprint {
        Some(path) => Some(Voiceprint::load(path)?),
        None => None,
    };
    let engine = Engine::new(EngineOptions {
        lib_dir: config.lib_dir.as_deref(),
        store,
        language: config.language.as_deref(),
        threads: config.threads.max(1),
        need_vad: true,
        need_speaker: need_speaker || voiceprint.is_some(),
        need_asr,
        asr_model: config.asr_model.as_str(),
        disabled_asr_models: &config.disabled_asr_models,
        clean: config.clean_sound,
    })?;
    let version = engine.sherpa_version();
    let chosen = engine.asr_model();
    let (parts, vad) = engine.into_parts();
    let vad = vad.context("microphone mode needs the VAD model")?;
    Ok(LoadedParts {
        parts,
        vad,
        voiceprint,
        version,
        asr_model: chosen,
    })
}
