use std::sync::Arc;

use anyhow::{Context, Result};

use crate::abi::{Recognizer, Sherpa, SpeakerExtractor, Vad};
use crate::chunker::{self, Span};
use crate::models::{AsrModel, Role, Store};

use super::parts::RecognitionParts;
use super::VAD_PARAMS;

pub struct Engine {
    sherpa: Arc<Sherpa>,
    pub(in crate::pipeline) recognizer: Option<Recognizer>,
    pub(in crate::pipeline) vad: Option<Vad>,
    pub(in crate::pipeline) extractor: Option<SpeakerExtractor>,
    pub(in crate::pipeline) clean: bool,
    asr_model: Option<AsrModel>,
}

pub struct EngineOptions<'a> {
    pub lib_dir: Option<&'a std::path::Path>,
    pub store: &'a Store,
    pub language: Option<&'a str>,
    pub threads: i32,
    pub need_vad: bool,
    pub need_speaker: bool,
    /// Offline final ASR model (SenseVoice by default, Qwen3-ASR optionally).
    pub need_asr: bool,
    /// Selects the final ASR model: "sensevoice" (default) or "qwen3-0.6b".
    pub asr_model: &'a str,
    /// Model ids turned off in settings; skipped, falling back to the other.
    pub disabled_asr_models: &'a [String],
    /// Sound processing before recognition (high-pass, level, limiter).
    pub clean: bool,
}

impl Engine {
    pub fn new(options: EngineOptions<'_>) -> Result<Self> {
        let lib_dir = crate::abi::resolve_lib_dir(options.lib_dir)?;
        let sherpa = Sherpa::shared(&lib_dir)?;

        let mut chosen_asr = None;
        let mut recognizer = None;
        if options.need_asr {
            let requested = AsrModel::from_id(options.asr_model);
            let mut last_error = None;
            for model in [requested, requested.other()] {
                if AsrModel::disabled(model.id(), options.disabled_asr_models) {
                    continue;
                }
                if !model.installed(options.store) {
                    last_error = Some(anyhow::anyhow!("model {} is not installed", model.label()));
                    continue;
                }
                let built = match model {
                    AsrModel::SenseVoice => (|| -> Result<Recognizer> {
                        let file = options.store.require(Role::AsrModel)?;
                        let tokens = options.store.require(Role::AsrTokens)?;
                        Recognizer::new(&sherpa, &file, &tokens, options.language, options.threads)
                    })(),
                    AsrModel::Qwen3 => (|| -> Result<Recognizer> {
                        options.store.ensure_qwen3_layout()?;
                        let conv = options.store.require(Role::Qwen3Conv)?;
                        let encoder = options.store.require(Role::Qwen3Encoder)?;
                        let decoder = options.store.require(Role::Qwen3Decoder)?;
                        let tokenizer = options.store.qwen3_tokenizer_dir();
                        Recognizer::new_qwen3(
                            &sherpa,
                            &conv,
                            &encoder,
                            &decoder,
                            &tokenizer,
                            options.threads,
                        )
                    })(),
                };
                match built {
                    Ok(handle) => {
                        chosen_asr = Some(model);
                        recognizer = Some(handle);
                        break;
                    }
                    Err(error) => last_error = Some(error),
                }
            }
            if recognizer.is_none() {
                return Err(last_error.unwrap_or_else(|| {
                    anyhow::anyhow!("no local ASR model is enabled; enable SenseVoice or Qwen3-ASR")
                }));
            }
        }

        let vad = if options.need_vad || options.need_speaker {
            let path = options.store.require(Role::Vad)?;
            Some(Vad::new(&sherpa, &path, VAD_PARAMS)?)
        } else {
            None
        };

        let extractor = if options.need_speaker {
            let path = options.store.require(Role::Speaker)?;
            Some(SpeakerExtractor::new(&sherpa, &path)?)
        } else {
            None
        };

        Ok(Self {
            sherpa,
            recognizer,
            vad,
            extractor,
            clean: options.clean,
            asr_model: chosen_asr,
        })
    }

    /// The final ASR model actually loaded (may differ from the requested one
    /// after falling back when it was turned off or unavailable).
    pub fn asr_model(&self) -> Option<AsrModel> {
        self.asr_model
    }

    pub fn sherpa(&self) -> &Arc<Sherpa> {
        &self.sherpa
    }

    pub fn transcribe_span(&self, samples: &[f32], sample_rate: u32, span: Span) -> Result<String> {
        let window = &samples[span.start.min(samples.len())..span.end.min(samples.len())];
        let recognizer = self
            .recognizer
            .as_ref()
            .context("final ASR model is not loaded")?;
        let result = recognizer.transcribe(window, sample_rate as i32)?;
        Ok(chunker::clean_text(&result.text))
    }

    pub fn vad(&self) -> Option<&Vad> {
        self.vad.as_ref()
    }

    pub fn extractor(&self) -> Option<&SpeakerExtractor> {
        self.extractor.as_ref()
    }

    /// Runtime version string, surfaced to the UI without a second DLL load.
    pub fn sherpa_version(&self) -> Option<String> {
        Some(self.sherpa.version())
    }

    /// Split the engine: recognition parts move to the transcription thread,
    /// the VAD stays with the audio-consumption thread.
    pub fn into_parts(self) -> (RecognitionParts, Option<Vad>) {
        (
            RecognitionParts {
                recognizer: self.recognizer,
                extractor: self.extractor,
                clean: self.clean,
                scratch: Default::default(),
            },
            self.vad,
        )
    }
}
