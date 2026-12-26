use std::path::Path;

use anyhow::Result;
use local_voice::audio::{read_wav, to_target_rate, TARGET_RATE};
use local_voice::chunker;
use local_voice::dictionary::Dictionary;
use local_voice::gate::{thresholds, Voiceprint};
use local_voice::models::Store;
use local_voice::pipeline::{Engine, EngineOptions};

use super::super::{load_dictionary, load_settings};

#[allow(clippy::too_many_arguments)]
pub(crate) fn transcribe(
    store: &Store,
    lib_dir: Option<&Path>,
    wav: &Path,
    language: &str,
    asr_model: &str,
    json: bool,
    use_vad: bool,
    no_dict: bool,
    voiceprint: Option<&Path>,
    strictness: &str,
    threads: i32,
) -> Result<()> {
    let limits = thresholds(strictness)?;
    let print = match voiceprint {
        Some(path) => Some(Voiceprint::load(path)?),
        None => None,
    };
    let normalized = chunker::normalize_language(language);
    let dictionary = if no_dict {
        Dictionary::default()
    } else {
        load_dictionary(store.home())
    };

    let clip = read_wav(wav)?;
    let samples = to_target_rate(clip);

    let settings = load_settings(store.home());
    let mut engine = Engine::new(EngineOptions {
        lib_dir,
        store,
        language: normalized.as_deref(),
        threads,
        need_vad: use_vad,
        need_speaker: print.is_some(),
        need_asr: true,
        asr_model,
        disabled_asr_models: &settings.models.disabled_models,
        clean: settings.engine.sound_clean,
    })?;

    let mut report = engine.transcribe(&samples, TARGET_RATE, use_vad, print.as_ref(), limits)?;
    let polish = local_voice::rewrite::PolishOptions::load(store.home(), &settings);
    for segment in report.segments.iter_mut() {
        segment.text = local_voice::rewrite::polish(&segment.text, &dictionary, &polish);
    }
    report.text = local_voice::rewrite::polish(&report.text, &dictionary, &polish);

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", report.text);
    }

    Ok(())
}
