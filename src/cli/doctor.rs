use std::path::Path;

use anyhow::Result;
use local_voice::abi::{resolve_lib_dir, Sherpa};
use local_voice::models::{asset, Role, Store, ASSETS};
use local_voice::pipeline::default_threads;

use super::doctor_text::doctor_text;
use super::load_dictionary;

pub(super) fn doctor(store: &Store, lib_dir: Option<&Path>, json: bool) -> Result<()> {
    let lib = resolve_lib_dir(lib_dir);
    let mut version = None;
    let mut lib_ok = false;
    let mut lib_error = None;

    match &lib {
        Ok(dir) => match Sherpa::shared(dir) {
            Ok(sherpa) => {
                lib_ok = true;
                version = Some(sherpa.version());
            }
            Err(error) => lib_error = Some(format!("{error:#}")),
        },
        Err(error) => lib_error = Some(format!("{error:#}")),
    }

    let statuses: Vec<(&'static str, bool, u64)> = store
        .statuses()
        .into_iter()
        .map(|(asset, installed)| (asset.file, installed, asset.bytes))
        .collect();

    let dictionary = load_dictionary(store.home());

    if json {
        let payload = serde_json::json!({
            "home": store.home().display().to_string(),
            "models_dir": store.models_dir().display().to_string(),
            "lib_dir": lib.as_ref().map(|dir| dir.display().to_string()).ok(),
            "sherpa_version": version,
            "abi_ok": local_voice::abi::abi_offsets_ok(),
            "threads": default_threads(),
            "dictionary_terms": dictionary.entries.len(),
            "dictionary_variants": dictionary.variant_count(),
            "ready_for_dictation": store.ready_for_dictation(false, true),
            "speaker_installed": store.is_installed(asset(Role::Speaker)),
            "models": statuses.iter().map(|(file, installed, bytes)| {
                let present = ASSETS.iter().find(|asset| asset.file == *file).map(|asset| store.is_present(asset)).unwrap_or(false);
                serde_json::json!({
                    "file": file,
                    "installed": installed,
                    "present": present,
                    "bytes": bytes,
                })
            }).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(());
    }

    doctor_text(store, &lib, version, lib_ok, lib_error, &dictionary)
}
