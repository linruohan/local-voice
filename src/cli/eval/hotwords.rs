use std::path::Path;

use anyhow::{bail, Result};
use local_voice::abi::{resolve_lib_dir, Sherpa};
use local_voice::audio::{read_wav, to_target_rate, TARGET_RATE};
use local_voice::models::{Role, Store};

use super::super::{load_dictionary, load_settings};

pub(crate) fn eval_hotwords(
    home: &Path,
    lib_dir: Option<&Path>,
    wav: &Path,
    json: bool,
) -> Result<()> {
    let settings = load_settings(home);
    let dictionary = load_dictionary(home);
    let store = Store::resolve(Some(home))?;
    if !store.ready_for_streaming() {
        bail!("热词回放需要已安装的 X-ASR 流式模型");
    }
    let lib = resolve_lib_dir(lib_dir)?;
    let sherpa = Sherpa::shared(&lib)?;
    let vocab = store.ensure_bpe_vocab()?;
    let encoder = store.require(Role::StreamEncoder)?;
    let decoder = store.require(Role::StreamDecoder)?;
    let joiner = store.require(Role::StreamJoiner)?;
    let tokens = store.require(Role::StreamTokens)?;
    let recognizer = local_voice::abi::OnlineRecognizer::with_hotwords(
        &sherpa,
        &local_voice::abi::OnlineModel {
            encoder: &encoder,
            decoder: &decoder,
            joiner: &joiner,
            tokens: &tokens,
        },
        settings.engine.threads.max(1),
        vocab.as_deref(),
        settings.hotword_score(),
    )?;
    let clip = read_wav(wav)?;
    let samples = to_target_rate(clip);
    let mut targets = dictionary.hotword_terms();
    targets.retain(|term| term.chars().count() > 1);
    targets.truncate(8);
    if targets.is_empty() {
        targets.push("今天天气不错".to_string());
    }
    let mut distractors = Vec::new();
    for entry in &dictionary.entries {
        if !targets.iter().any(|term| term == &entry.term) {
            continue;
        }
        for variant in &entry.variants {
            if variant.chars().count() > 1 && !distractors.iter().any(|known| known == variant) {
                distractors.push(variant.clone());
            }
        }
    }
    if distractors.is_empty() {
        distractors.push("干扰热词".to_string());
    }
    let none = decode_stream(&recognizer, &samples, &[])?;
    let reference = decode_stream(&recognizer, &samples, &targets)?;
    let distractor = decode_stream(&recognizer, &samples, &distractors)?;
    let report =
        local_voice::eval::hotword_report(&none, &reference, &distractor, &targets, &distractors);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for arm in &report.arms {
            println!(
                "{} 目标命中 {} 干扰命中 {} 相对无热词有变化 {}",
                arm.name,
                arm.target_hits,
                arm.distractor_hits,
                if arm.changed { "是" } else { "否" }
            );
        }
    }
    Ok(())
}

fn decode_stream(
    recognizer: &local_voice::abi::OnlineRecognizer,
    samples: &[f32],
    hotwords: &[String],
) -> Result<String> {
    let stream = recognizer.create_stream_with_hotwords(hotwords)?;
    for chunk in samples.chunks(3_200) {
        stream.accept(chunk, TARGET_RATE as i32);
        stream.decode_ready();
    }
    let tail = vec![0.0f32; 8_000];
    stream.accept(&tail, TARGET_RATE as i32);
    stream.finish();
    Ok(stream.text().trim().to_string())
}
