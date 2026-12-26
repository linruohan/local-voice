use std::sync::Arc;

use anyhow::{Context, Result};

use crate::abi::{Recognizer, Sherpa, SpeakerExtractor, Vad};
use crate::chunker::{self, Span};
use crate::models::{Role, Store};

use super::parts::RecognitionParts;
use super::VAD_PARAMS;

pub struct Engine {
    sherpa: Arc<Sherpa>,
    pub(in crate::pipeline) recognizer: Option<Recognizer>,
    pub(in crate::pipeline) vad: Option<Vad>,
    pub(in crate::pipeline) extractor: Option<SpeakerExtractor>,
    pub(in crate::pipeline) clean: bool,
}

pub struct EngineOptions<'a> {
    pub lib_dir: Option<&'a std::path::Path>,
    pub store: &'a Store,
    pub language: Option<&'a str>,
    pub threads: i32,
    pub need_vad: bool,
    pub need_speaker: bool,
    /// SenseVoice, the model every final text is recognized with (file
    /// transcription and dictation alike).
    pub need_asr: bool,
    /// Sound processing before recognition (high-pass, level, limiter).
    pub clean: bool,
}

impl Engine {
    pub fn new(options: EngineOptions<'_>) -> Result<Self> {
        let lib_dir = crate::abi::resolve_lib_dir(options.lib_dir)?;
        let sherpa = Sherpa::shared(&lib_dir)?;

        let recognizer = if options.need_asr {
            let model = options.store.require(Role::AsrModel)?;
            let tokens = options.store.require(Role::AsrTokens)?;
            Some(Recognizer::new(
                &sherpa,
                &model,
                &tokens,
                options.language,
                options.threads,
            )?)
        } else {
            None
        };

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
        })
    }

    pub fn sherpa(&self) -> &Arc<Sherpa> {
        &self.sherpa
    }

    pub fn transcribe_span(&self, samples: &[f32], sample_rate: u32, span: Span) -> Result<String> {
        let window = &samples[span.start.min(samples.len())..span.end.min(samples.len())];
        let recognizer = self
            .recognizer
            .as_ref()
            .context("SenseVoice is not loaded")?;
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
            },
            self.vad,
        )
    }
}
