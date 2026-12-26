use anyhow::Result;
use local_voice::dictionary::Dictionary;
use local_voice::models::{asset, Role, Store, ASSETS};
use local_voice::pipeline::default_threads;

use super::human_bytes;

pub(super) fn doctor_text(
    store: &Store,
    lib: &Result<std::path::PathBuf, anyhow::Error>,
    version: Option<String>,
    lib_ok: bool,
    lib_error: Option<String>,
    dictionary: &Dictionary,
) -> Result<()> {
    println!("home        {}", store.home().display());
    println!("models      {}", store.models_dir().display());
    match &lib {
        Ok(dir) => println!("libs        {}", dir.display()),
        Err(_) => println!("libs        <not found>"),
    }
    println!(
        "sherpa      {}",
        version
            .clone()
            .unwrap_or_else(|| "<unavailable>".to_string())
    );
    println!(
        "abi         {}",
        if local_voice::abi::abi_offsets_ok() {
            "ok"
        } else {
            "MISMATCH"
        }
    );
    store.prune_install_cache();
    println!("threads     {}", default_threads());
    println!(
        "dictionary  {} terms, {} variants",
        dictionary.entries.len(),
        dictionary.variant_count()
    );
    println!();
    for asset in ASSETS.iter() {
        let label = if store.is_installed(asset) {
            "ok"
        } else if store.is_present(asset) {
            "unverified"
        } else {
            "missing"
        };
        println!(
            "{:<12} {:<40} {:>10} {}",
            asset.role.label(),
            asset.file,
            human_bytes(asset.bytes),
            label
        );
    }
    println!();

    if !lib_ok {
        println!(
            "hint: run scripts/fetch-sherpa.ps1 or pass --lib-dir with sherpa-onnx-c-api.dll + onnxruntime.dll"
        );
        if let Some(error) = lib_error {
            println!("detail: {error}");
        }
    }
    if store.needs_verify() {
        println!(
            "hint: model files are present but not checksummed; run `local-voice models verify`"
        );
    }
    if store.missing_for_dictation(false, true) > 0 {
        println!("hint: `local-voice models download --source hf`, `models import <dir>` or `models pull <repo> <file>`");
    } else if !store.is_installed(asset(Role::Speaker)) {
        println!("note: speaker model is missing; dictation works with the voiceprint gate off, enrollment still needs `models import` or `models pull`");
    }
    if !store.ready_for_streaming() && store.ready_for_dictation(false, false) {
        println!("note: X-ASR streaming models are missing; switch settings to offline or run `models download`");
    } else if store.ready_for_streaming() && !store.ready_for_hotwords() {
        println!("note: X-ASR bpe.model is missing; streaming still works, hotwords stay off until `models download`");
    }

    Ok(())
}
