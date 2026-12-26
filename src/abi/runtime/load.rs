use std::path::Path;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use libloading::Library;

use super::super::symbols::*;
use super::super::{dll_names, prefer_dll_dir};
use super::Sherpa;

impl Sherpa {
    pub fn load(dir: &Path) -> Result<Self> {
        for name in dll_names() {
            let path = dir.join(name);
            if !path.is_file() {
                bail!("missing {} in {}", name, dir.display());
            }
        }

        prefer_dll_dir(dir)?;

        let ort_path = dir.join("onnxruntime.dll");
        let ort = unsafe { Library::new(&ort_path) }
            .with_context(|| format!("failed to load {}", ort_path.display()))?;

        let lib_path = dir.join("sherpa-onnx-c-api.dll");
        let lib = unsafe { Library::new(&lib_path) }
            .with_context(|| format!("failed to load {}", lib_path.display()))?;

        unsafe {
            let create_recognizer = *lib
                .get::<FnCreateRecognizer>(b"SherpaOnnxCreateOfflineRecognizer\0")
                .context("symbol SherpaOnnxCreateOfflineRecognizer missing")?;
            let destroy_recognizer = *lib
                .get::<FnDestroyRecognizer>(b"SherpaOnnxDestroyOfflineRecognizer\0")
                .context("symbol SherpaOnnxDestroyOfflineRecognizer missing")?;
            let create_stream = *lib
                .get::<FnCreateOfflineStream>(b"SherpaOnnxCreateOfflineStream\0")
                .context("symbol SherpaOnnxCreateOfflineStream missing")?;
            let destroy_stream = *lib
                .get::<FnDestroyOfflineStream>(b"SherpaOnnxDestroyOfflineStream\0")
                .context("symbol SherpaOnnxDestroyOfflineStream missing")?;
            let accept = *lib
                .get::<FnAcceptWaveformOffline>(b"SherpaOnnxAcceptWaveformOffline\0")
                .context("symbol SherpaOnnxAcceptWaveformOffline missing")?;
            let decode = *lib
                .get::<FnDecodeOfflineStream>(b"SherpaOnnxDecodeOfflineStream\0")
                .context("symbol SherpaOnnxDecodeOfflineStream missing")?;
            let get_result = *lib
                .get::<FnGetOfflineStreamResult>(b"SherpaOnnxGetOfflineStreamResult\0")
                .context("symbol SherpaOnnxGetOfflineStreamResult missing")?;
            let destroy_result = *lib
                .get::<FnDestroyOfflineRecognizerResult>(
                    b"SherpaOnnxDestroyOfflineRecognizerResult\0",
                )
                .context("symbol SherpaOnnxDestroyOfflineRecognizerResult missing")?;
            let create_vad = *lib
                .get::<FnCreateVad>(b"SherpaOnnxCreateVoiceActivityDetector\0")
                .context("symbol SherpaOnnxCreateVoiceActivityDetector missing")?;
            let destroy_vad = *lib
                .get::<FnDestroyVad>(b"SherpaOnnxDestroyVoiceActivityDetector\0")
                .context("symbol SherpaOnnxDestroyVoiceActivityDetector missing")?;
            let vad_accept = *lib
                .get::<FnVadAccept>(b"SherpaOnnxVoiceActivityDetectorAcceptWaveform\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorAcceptWaveform missing")?;
            let vad_empty = *lib
                .get::<FnVadEmpty>(b"SherpaOnnxVoiceActivityDetectorEmpty\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorEmpty missing")?;
            let vad_detected = *lib
                .get::<FnVadDetected>(b"SherpaOnnxVoiceActivityDetectorDetected\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorDetected missing")?;
            let vad_pop = *lib
                .get::<FnVadPop>(b"SherpaOnnxVoiceActivityDetectorPop\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorPop missing")?;
            let vad_front = *lib
                .get::<FnVadFront>(b"SherpaOnnxVoiceActivityDetectorFront\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorFront missing")?;
            let vad_flush = *lib
                .get::<FnVadFlush>(b"SherpaOnnxVoiceActivityDetectorFlush\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorFlush missing")?;
            let vad_reset = *lib
                .get::<FnVadReset>(b"SherpaOnnxVoiceActivityDetectorReset\0")
                .context("symbol SherpaOnnxVoiceActivityDetectorReset missing")?;
            let destroy_segment = *lib
                .get::<FnDestroySegment>(b"SherpaOnnxDestroySpeechSegment\0")
                .context("symbol SherpaOnnxDestroySpeechSegment missing")?;
            let create_extractor = *lib
                .get::<FnCreateExtractor>(b"SherpaOnnxCreateSpeakerEmbeddingExtractor\0")
                .context("symbol SherpaOnnxCreateSpeakerEmbeddingExtractor missing")?;
            let destroy_extractor = *lib
                .get::<FnDestroyExtractor>(b"SherpaOnnxDestroySpeakerEmbeddingExtractor\0")
                .context("symbol SherpaOnnxDestroySpeakerEmbeddingExtractor missing")?;
            let extractor_dim = *lib
                .get::<FnExtractorDim>(b"SherpaOnnxSpeakerEmbeddingExtractorDim\0")
                .context("symbol SherpaOnnxSpeakerEmbeddingExtractorDim missing")?;
            let extractor_stream = *lib
                .get::<FnExtractorStream>(b"SherpaOnnxSpeakerEmbeddingExtractorCreateStream\0")
                .context("symbol SherpaOnnxSpeakerEmbeddingExtractorCreateStream missing")?;
            let extractor_ready = *lib
                .get::<FnExtractorReady>(b"SherpaOnnxSpeakerEmbeddingExtractorIsReady\0")
                .context("symbol SherpaOnnxSpeakerEmbeddingExtractorIsReady missing")?;
            let extractor_compute = *lib
                .get::<FnExtractorCompute>(b"SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding\0")
                .context("symbol SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding missing")?;
            let destroy_embedding = *lib
                .get::<FnDestroyEmbedding>(b"SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding\0")
                .context("symbol SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding missing")?;
            let online_accept = *lib
                .get::<FnOnlineAccept>(b"SherpaOnnxOnlineStreamAcceptWaveform\0")
                .context("symbol SherpaOnnxOnlineStreamAcceptWaveform missing")?;
            let online_finished = *lib
                .get::<FnOnlineFinished>(b"SherpaOnnxOnlineStreamInputFinished\0")
                .context("symbol SherpaOnnxOnlineStreamInputFinished missing")?;
            let destroy_online_stream = *lib
                .get::<FnDestroyOnlineStream>(b"SherpaOnnxDestroyOnlineStream\0")
                .context("symbol SherpaOnnxDestroyOnlineStream missing")?;
            let create_online_recognizer = *lib
                .get::<FnCreateOnlineRecognizer>(b"SherpaOnnxCreateOnlineRecognizer\0")
                .context("symbol SherpaOnnxCreateOnlineRecognizer missing")?;
            let destroy_online_recognizer = *lib
                .get::<FnDestroyOnlineRecognizer>(b"SherpaOnnxDestroyOnlineRecognizer\0")
                .context("symbol SherpaOnnxDestroyOnlineRecognizer missing")?;
            let create_online_stream = *lib
                .get::<FnCreateOnlineStream>(b"SherpaOnnxCreateOnlineStream\0")
                .context("symbol SherpaOnnxCreateOnlineStream missing")?;
            let create_online_stream_with_hotwords = lib
                .get::<FnCreateOnlineStreamWithHotwords>(
                    b"SherpaOnnxCreateOnlineStreamWithHotwords\0",
                )
                .ok()
                .map(|symbol| *symbol);
            let online_ready = *lib
                .get::<FnOnlineReady>(b"SherpaOnnxIsOnlineStreamReady\0")
                .context("symbol SherpaOnnxIsOnlineStreamReady missing")?;
            let decode_online = *lib
                .get::<FnDecodeOnline>(b"SherpaOnnxDecodeOnlineStream\0")
                .context("symbol SherpaOnnxDecodeOnlineStream missing")?;
            let get_online_result = *lib
                .get::<FnGetOnlineResult>(b"SherpaOnnxGetOnlineStreamResult\0")
                .context("symbol SherpaOnnxGetOnlineStreamResult missing")?;
            let destroy_online_result = *lib
                .get::<FnDestroyOnlineResult>(b"SherpaOnnxDestroyOnlineRecognizerResult\0")
                .context("symbol SherpaOnnxDestroyOnlineRecognizerResult missing")?;
            let online_reset = *lib
                .get::<FnOnlineReset>(b"SherpaOnnxOnlineStreamReset\0")
                .context("symbol SherpaOnnxOnlineStreamReset missing")?;
            let online_is_endpoint = *lib
                .get::<FnOnlineIsEndpoint>(b"SherpaOnnxOnlineStreamIsEndpoint\0")
                .context("symbol SherpaOnnxOnlineStreamIsEndpoint missing")?;
            let version = *lib
                .get::<FnVersion>(b"SherpaOnnxGetVersionStr\0")
                .context("symbol SherpaOnnxGetVersionStr missing")?;

            Ok(Self {
                _lib: Arc::new(lib),
                _ort: Arc::new(ort),
                create_recognizer,
                destroy_recognizer,
                create_stream,
                destroy_stream,
                accept,
                decode,
                get_result,
                destroy_result,
                create_vad,
                destroy_vad,
                vad_accept,
                vad_empty,
                vad_detected,
                vad_pop,
                vad_front,
                vad_flush,
                vad_reset,
                destroy_segment,
                create_extractor,
                destroy_extractor,
                extractor_dim,
                extractor_stream,
                extractor_ready,
                extractor_compute,
                destroy_embedding,
                online_accept,
                online_finished,
                destroy_online_stream,
                create_online_recognizer,
                destroy_online_recognizer,
                create_online_stream,
                create_online_stream_with_hotwords,
                online_ready,
                decode_online,
                get_online_result,
                destroy_online_result,
                online_reset,
                online_is_endpoint,
                version,
            })
        }
    }
}
