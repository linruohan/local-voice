use std::path::{Path, PathBuf};

use super::super::*;

#[test]
fn handwritten_offsets_match_vendored_header() {
    let measured = measure_header_layout();
    let expected = [
        ("recognizer_size", RECOGNIZER_CONFIG_SIZE),
        ("feat_sample_rate", 0),
        ("feat_dim", 4),
        ("tokens", MODEL_TOKENS_OFFSET),
        ("num_threads", MODEL_NUM_THREADS_OFFSET),
        ("debug", MODEL_DEBUG_OFFSET),
        ("provider", MODEL_PROVIDER_OFFSET),
        ("sense_model", SENSE_VOICE_MODEL_OFFSET),
        ("sense_lang", SENSE_VOICE_LANGUAGE_OFFSET),
        ("sense_itn", SENSE_VOICE_ITN_OFFSET),
        ("decoding", DECODING_METHOD_OFFSET),
        ("vad_size", VAD_CONFIG_SIZE),
        ("vad_model", VAD_MODEL_OFFSET),
        ("vad_threshold", VAD_THRESHOLD_OFFSET),
        ("vad_min_silence", VAD_MIN_SILENCE_OFFSET),
        ("vad_min_speech", VAD_MIN_SPEECH_OFFSET),
        ("vad_window", VAD_WINDOW_SIZE_OFFSET),
        ("vad_max_speech", VAD_MAX_SPEECH_OFFSET),
        ("vad_sample_rate", VAD_SAMPLE_RATE_OFFSET),
        ("vad_threads", VAD_NUM_THREADS_OFFSET),
        ("vad_provider", VAD_PROVIDER_OFFSET),
        ("vad_debug", VAD_DEBUG_OFFSET),
        ("speaker_size", SPEAKER_CONFIG_SIZE),
        ("speaker_model", SPEAKER_MODEL_OFFSET),
        ("speaker_threads", SPEAKER_NUM_THREADS_OFFSET),
        ("speaker_debug", SPEAKER_DEBUG_OFFSET),
        ("speaker_provider", SPEAKER_PROVIDER_OFFSET),
        ("segment_size", SEGMENT_SIZE),
        ("segment_samples", SEGMENT_SAMPLES_OFFSET),
        ("segment_n", SEGMENT_N_OFFSET),
        ("result_size", RESULT_SIZE),
        ("result_text", RESULT_TEXT_OFFSET),
        ("result_lang", RESULT_LANG_OFFSET),
        ("online_config_size", ONLINE_CONFIG_SIZE),
        ("online_encoder", ONLINE_ENCODER_OFFSET),
        ("online_decoder", ONLINE_DECODER_OFFSET),
        ("online_joiner", ONLINE_JOINER_OFFSET),
        ("online_tokens", ONLINE_TOKENS_OFFSET),
        ("online_threads", ONLINE_NUM_THREADS_OFFSET),
        ("online_provider", ONLINE_PROVIDER_OFFSET),
        ("online_debug", ONLINE_DEBUG_OFFSET),
        ("online_decoding", ONLINE_DECODING_OFFSET),
        ("online_modeling_unit", ONLINE_MODELING_UNIT_OFFSET),
        ("online_bpe_vocab", ONLINE_BPE_VOCAB_OFFSET),
        ("online_max_active_paths", ONLINE_MAX_ACTIVE_PATHS_OFFSET),
        ("online_enable_endpoint", ONLINE_ENABLE_ENDPOINT_OFFSET),
        ("online_rule1", ONLINE_RULE1_OFFSET),
        ("online_rule2", ONLINE_RULE2_OFFSET),
        ("online_rule3", ONLINE_RULE3_OFFSET),
        ("online_hotwords_score", ONLINE_HOTWORDS_SCORE_OFFSET),
        ("qwen_model_type", 128),
        ("qwen_conv", 416),
        ("qwen_encoder", 424),
        ("qwen_decoder", 432),
        ("qwen_tokenizer", 440),
        ("qwen_max_total_len", 448),
        ("qwen_max_new_tokens", 452),
        ("qwen_temperature", 456),
        ("qwen_top_p", 460),
        ("qwen_seed", 464),
        ("qwen_hotwords", 472),
    ];
    for (name, value) in expected {
        let got = measured
            .get(name)
            .copied()
            .unwrap_or_else(|| panic!("header probe missing {name}"));
        assert_eq!(
            got, value,
            "{name} drifted from third_party/sherpa-onnx/c-api.h"
        );
    }
}

fn measure_header_layout() -> std::collections::HashMap<String, usize> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = manifest.join("tests").join("sherpa_abi_layout.c");
    let include = manifest.join("third_party").join("sherpa-onnx");
    let output =
        std::env::temp_dir().join(format!("local-voice-abi-layout-{}.exe", std::process::id()));
    compile_header_probe(&source, &include, &output);
    let probe = std::process::Command::new(&output)
        .output()
        .expect("run ABI layout probe");
    let _ = std::fs::remove_file(&output);
    assert!(
        probe.status.success(),
        "ABI layout probe failed: {}",
        String::from_utf8_lossy(&probe.stderr)
    );
    String::from_utf8_lossy(&probe.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let name = parts.next()?.to_string();
            let value = parts.next()?.parse().ok()?;
            Some((name, value))
        })
        .collect()
}

fn compile_header_probe(source: &Path, include: &Path, output: &Path) {
    if compile_with("clang", source, include, output)
        || compile_with("gcc", source, include, output)
        || compile_with_msvc(source, include, output)
    {
        return;
    }
    panic!("need clang, gcc, or MSVC cl to verify sherpa ABI against c-api.h");
}

fn compile_with(compiler: &str, source: &Path, include: &Path, output: &Path) -> bool {
    std::process::Command::new(compiler)
        .arg(format!("-I{}", include.display()))
        .arg("-o")
        .arg(output)
        .arg(source)
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn compile_with_msvc(source: &Path, include: &Path, output: &Path) -> bool {
    if std::process::Command::new("cl")
        .arg("/nologo")
        .arg(format!("/I{}", include.display()))
        .arg(format!("/Fe:{}", output.display()))
        .arg(source)
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
    {
        return true;
    }

    let vswhere =
        PathBuf::from(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
    if !vswhere.is_file() {
        return false;
    }
    let Ok(found) = std::process::Command::new(&vswhere)
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ])
        .output()
    else {
        return false;
    };
    let install = String::from_utf8_lossy(&found.stdout).trim().to_string();
    if install.is_empty() {
        return false;
    }
    let vcvars = PathBuf::from(install)
        .join("VC")
        .join("Auxiliary")
        .join("Build")
        .join("vcvars64.bat");
    if !vcvars.is_file() {
        return false;
    }
    let command = format!(
        "call \"{}\" && cl /nologo /I\"{}\" /Fe:\"{}\" \"{}\"",
        vcvars.display(),
        include.display(),
        output.display(),
        source.display()
    );
    std::process::Command::new("cmd")
        .args(["/C", &command])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
