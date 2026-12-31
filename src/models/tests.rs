use std::fs;
use std::io::ErrorKind;

use sha2::{Digest, Sha256};

use super::download::{content_range_total, resolve_redirect, retryable_io, retryable_status};
use super::hash::Sha256State;
use super::*;

#[test]
fn local_names_are_short_hashes() {
    let name = local_name(asset(Role::Vad));
    assert!(name.starts_with("9e2449e1087496d8-"));
    assert!(name.ends_with("silero_vad.onnx"));
}

#[test]
fn asset_sizes_match_manifest() {
    assert_eq!(ASSETS.len(), 15);
    assert_eq!(asset(Role::AsrModel).bytes, 239_233_841);
    assert_eq!(asset(Role::StreamEncoder).bytes, 155_278_641);
    assert_eq!(asset(Role::StreamBpe).bytes, 119_265);
    assert!(Role::StreamEncoder.is_streaming());
    assert!(Role::StreamBpe.is_streaming());
    assert!(!Role::AsrModel.is_streaming());
}

#[test]
fn retries_transient_http_failures() {
    assert!(retryable_status(503));
    assert!(retryable_status(504));
    assert!(retryable_status(429));
    assert!(!retryable_status(404));
    assert!(!retryable_status(403));
    assert!(retryable_io(ErrorKind::UnexpectedEof));
    assert!(retryable_io(ErrorKind::ConnectionReset));
    assert!(!retryable_io(ErrorKind::PermissionDenied));
    assert_eq!(content_range_total("bytes 8192-54999/55000"), Some(55000));
    assert_eq!(content_range_total("bytes 8192-54999/*"), None);
    assert_eq!(
        resolve_redirect(
            "https://hf-mirror.com/owner/repo/resolve/main/tokens.txt",
            "/api/resolve-cache/models/owner/repo/tokens.txt"
        )
        .unwrap(),
        "https://hf-mirror.com/api/resolve-cache/models/owner/repo/tokens.txt"
    );
}

#[test]
fn same_file_detects_identical_paths() {
    let dir = std::env::temp_dir().join(format!("local-voice-same-file-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("model.bin");
    fs::write(&path, b"abc").expect("write");
    assert!(same_file(&path, &path));
    let other = dir.join("other.bin");
    fs::write(&other, b"abc").expect("write");
    assert!(!same_file(&path, &other));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn present_files_without_markers_need_verify() {
    let dir = std::env::temp_dir().join(format!("local-voice-unverified-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let store = Store::new(&dir);
    let asset = asset(Role::Vad);
    let path = store.path(asset);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = fs::File::create(&path).unwrap();
    file.set_len(asset.bytes).unwrap();
    assert!(store.is_present(asset));
    assert!(!store.is_installed(asset));
    assert!(store.needs_verify());
    let error = store.require(Role::Vad).unwrap_err().to_string();
    assert!(error.contains("not verified"), "{error}");
    fs::write(store.marker(asset), b"ok").unwrap();
    assert!(store.is_installed(asset));
    assert!(!store.needs_verify());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn prune_install_cache_drops_unused_hf_zipformer() {
    let dir = std::env::temp_dir().join(format!("local-voice-prune-hf-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let store = Store::new(&dir);
    let leftover = store
        .models_dir()
        .join("cache")
        .join("hf")
        .join(UNUSED_HF_REPOS[0]);
    fs::create_dir_all(&leftover).unwrap();
    fs::write(leftover.join("encoder-epoch-99-avg-1.int8.onnx"), b"old").unwrap();
    let keep = store
        .models_dir()
        .join("cache")
        .join("hf")
        .join("someone__custom-model");
    fs::create_dir_all(&keep).unwrap();
    fs::write(keep.join("model.onnx"), b"keep").unwrap();
    store.prune_install_cache();
    assert!(!leftover.exists());
    assert!(keep.join("model.onnx").is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dictation_does_not_require_speaker_when_gate_is_off() {
    let dir = std::env::temp_dir().join(format!("local-voice-ready-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::new(&dir);
    assert!(!store.ready_for_dictation(false, false));
    assert!(!store.ready_for_dictation(false, true));
    assert_eq!(store.missing_for_dictation(false, false), 3);
    assert_eq!(store.missing_for_dictation(true, false), 4);
    assert_eq!(store.missing_for_dictation(false, true), 7);
    assert_eq!(store.missing_for_dictation(true, true), 8);
    assert_eq!(Store::required_for_dictation(false, false).count(), 3);
    assert_eq!(Store::required_for_dictation(true, false).count(), 4);
    assert_eq!(Store::required_for_dictation(false, true).count(), 7);
    assert_eq!(
        Store::required_for_dictation_with(false, true, "qwen3-0.6b").count(),
        11
    );
}

#[test]
fn checkpointed_hasher_matches_sha2() {
    let payload: Vec<u8> = (0..200_000).map(|index| (index % 251) as u8).collect();
    for len in [0usize, 1, 55, 56, 63, 64, 65, 1_000, payload.len()] {
        let mut hasher = Sha256State::new();
        hasher.update(&payload[..len]);
        assert_eq!(
            hex::encode(hasher.finalize()),
            hex::encode(Sha256::digest(&payload[..len])),
            "length {len}"
        );
    }

    let split = 80_000;
    let mut hasher = Sha256State::new();
    hasher.update(&payload[..split]);
    let dir = std::env::temp_dir().join(format!("local-voice-hasher-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let sidecar = dir.join("model.part.sha");
    hasher.save(&sidecar).unwrap();
    let mut restored = Sha256State::load(&sidecar, split as u64).expect("checkpoint");
    restored.update(&payload[split..]);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(
        hex::encode(restored.finalize()),
        hex::encode(Sha256::digest(&payload))
    );
    assert!(Sha256State::load(&sidecar, split as u64).is_none());
}

#[test]
fn catalog_lists_qwen3_and_others() {
    use super::selection::{catalog_model, entry_assets, AsrModel, CATALOG};
    assert!(CATALOG.len() >= 5);
    let qwen = catalog_model("qwen3-0.6b").expect("qwen3 entry");
    assert!(qwen.download);
    assert_eq!(qwen.assets().count(), 6);
    assert!(entry_assets(qwen).iter().any(|a| a.role == Role::Vad));
    assert_eq!(AsrModel::from_id("qwen3-0.6b"), AsrModel::Qwen3);
    assert_eq!(AsrModel::Qwen3.id(), "qwen3-0.6b");
    assert!(AsrModel::Qwen3.bytes() > 900_000_000);
    assert_eq!(catalog_model("sensevoice").unwrap().assets().count(), 2);
}

#[test]
fn hf_mirror_urls_fall_back() {
    let urls = crate::hf::resolve_urls("owner/repo", "tokenizer/vocab.json");
    assert!(urls.len() >= 2);
    assert!(urls[0].contains("/owner/repo/resolve/main/tokenizer/vocab.json"));
    assert!(urls.iter().any(|u| u.contains("hf-mirror.com")));
}

#[test]
fn qwen3_layout_copies_tokenizer_files() {
    let dir = std::env::temp_dir().join(format!("local-voice-qwen-layout-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let store = Store::new(&dir);
    for role in [
        Role::Qwen3Conv,
        Role::Qwen3Encoder,
        Role::Qwen3Decoder,
        Role::Qwen3Vocab,
        Role::Qwen3Merges,
        Role::Qwen3TokenizerConfig,
    ] {
        let item = asset(role);
        let path = store.path(item);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::File::create(&path).unwrap();
        file.set_len(item.bytes).unwrap();
        fs::write(store.marker(item), b"ok").unwrap();
    }
    assert!(store.ready_for_qwen3());
    assert!(store.ensure_qwen3_layout().unwrap());
    let tok = store.qwen3_tokenizer_dir();
    assert_eq!(
        fs::metadata(tok.join("vocab.json")).unwrap().len(),
        asset(Role::Qwen3Vocab).bytes
    );
    assert_eq!(
        fs::metadata(tok.join("merges.txt")).unwrap().len(),
        asset(Role::Qwen3Merges).bytes
    );
    assert_eq!(
        fs::metadata(tok.join("tokenizer_config.json"))
            .unwrap()
            .len(),
        asset(Role::Qwen3TokenizerConfig).bytes
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn effective_model_falls_back_when_one_is_closed_or_missing() {
    let dir = std::env::temp_dir().join(format!("local-voice-fallback-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let store = Store::new(&dir);
    for role in [
        Role::AsrModel,
        Role::AsrTokens,
        Role::Qwen3Conv,
        Role::Qwen3Encoder,
        Role::Qwen3Decoder,
        Role::Qwen3Vocab,
        Role::Qwen3Merges,
        Role::Qwen3TokenizerConfig,
    ] {
        let item = asset(role);
        let path = store.path(item);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::File::create(&path).unwrap();
        file.set_len(item.bytes).unwrap();
        fs::write(store.marker(item), b"ok").unwrap();
    }
    let none: Vec<String> = Vec::new();
    assert_eq!(
        AsrModel::effective(&store, "sensevoice", &none),
        Some(AsrModel::SenseVoice)
    );
    assert_eq!(
        AsrModel::effective(&store, "qwen3-0.6b", &none),
        Some(AsrModel::Qwen3)
    );
    let off_qwen = vec!["qwen3-0.6b".to_string()];
    assert_eq!(
        AsrModel::effective(&store, "qwen3-0.6b", &off_qwen),
        Some(AsrModel::SenseVoice)
    );
    let off_sense = vec!["sensevoice".to_string()];
    assert_eq!(
        AsrModel::effective(&store, "sensevoice", &off_sense),
        Some(AsrModel::Qwen3)
    );
    let both = vec!["sensevoice".to_string(), "qwen3-0.6b".to_string()];
    assert_eq!(AsrModel::effective(&store, "sensevoice", &both), None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn three_model_ids_and_labels_match_config() {
    use super::selection::{catalog_model, CATALOG};
    let ids: Vec<&str> = CATALOG
        .iter()
        .filter(|entry| matches!(entry.id, "sensevoice" | "qwen3-0.6b" | "x-asr"))
        .map(|entry| entry.id)
        .collect();
    assert_eq!(ids, vec!["sensevoice", "qwen3-0.6b", "x-asr"]);
    for id in &ids {
        let entry = catalog_model(id).unwrap();
        assert_eq!(entry.id, *id);
        assert_eq!(entry.label, *id);
    }
    assert_eq!(AsrModel::SenseVoice.id(), "sensevoice");
    assert_eq!(AsrModel::Qwen3.id(), "qwen3-0.6b");
    assert_eq!(AsrModel::Qwen3.label(), "qwen3-0.6b");
}

#[test]
fn canonical_model_ids_accept_legacy_names() {
    assert_eq!(AsrModel::canonical("sensevoice"), Some("sensevoice"));
    assert_eq!(
        AsrModel::canonical("SenseVoice-small (int8)"),
        Some("sensevoice")
    );
    assert_eq!(AsrModel::canonical("qwen3"), Some("qwen3-0.6b"));
    assert_eq!(AsrModel::canonical("qwen3-0.6b"), Some("qwen3-0.6b"));
    assert_eq!(
        AsrModel::canonical("Qwen3-ASR 0.6B (int8)"),
        Some("qwen3-0.6b")
    );
    assert_eq!(AsrModel::canonical("x-asr"), Some("x-asr"));
    assert_eq!(
        AsrModel::canonical("X-ASR 480ms 流式草稿 (int8)"),
        Some("x-asr")
    );
    assert_eq!(AsrModel::canonical("unknown-model"), None);
    assert_eq!(AsrModel::from_id("Qwen3-ASR 0.6B (int8)"), AsrModel::Qwen3);
}

#[test]
fn remove_model_deletes_only_its_files() {
    let dir = std::env::temp_dir().join(format!("local-voice-remove-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let store = Store::new(&dir);
    for role in [Role::AsrModel, Role::AsrTokens, Role::Vad] {
        let item = asset(role);
        let path = store.path(item);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::File::create(&path).unwrap();
        file.set_len(item.bytes).unwrap();
        fs::write(store.marker(item), b"ok").unwrap();
    }
    assert!(store.is_installed(asset(Role::AsrModel)));
    let removed = store.remove_model("sensevoice").unwrap();
    assert_eq!(removed.len(), 2);
    assert!(!store.path(asset(Role::AsrModel)).exists());
    assert!(!store.marker(asset(Role::AsrModel)).exists());
    assert!(!store.is_installed(asset(Role::AsrModel)));
    // VAD is shared and stays.
    assert!(store.is_installed(asset(Role::Vad)));
    assert!(store.remove_model("sensevoice").is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn install_zip_rejects_archive_without_models() {
    let dir = std::env::temp_dir().join(format!("local-voice-zip-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let zip_path = dir.join("models.zip");
    {
        let file = fs::File::create(&zip_path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        writer
            .start_file("readme.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut writer, b"hello").unwrap();
        writer.finish().unwrap();
    }
    let store = Store::new(dir.join("home"));
    let error = store.install_zip(&zip_path).unwrap_err();
    assert!(error.to_string().contains("no model files recognised"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn old_flat_layout_migrates_to_per_model_folders() {
    let dir = std::env::temp_dir().join(format!("local-voice-layout-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let first = Store::new(&dir);
    let models = first.models_dir().to_path_buf();
    let write_old = |path: std::path::PathBuf, body: &[u8]| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, body).unwrap();
    };
    let asr = asset(Role::AsrModel);
    write_old(models.join("asr").join(local_name(asr)), b"sv");
    write_old(
        models
            .join("asr")
            .join(format!("{}.verified", local_name(asr))),
        b"ok",
    );
    let vad = asset(Role::Vad);
    write_old(models.join(local_name(vad)), b"vad");
    let qwen = asset(Role::Qwen3Conv);
    write_old(
        models.join("asr").join("qwen3").join(local_name(qwen)),
        b"qw",
    );
    let vocab = asset(Role::Qwen3Vocab);
    write_old(
        models.join("asr").join("qwen3").join(local_name(vocab)),
        b"vocab",
    );
    write_old(
        models
            .join("asr")
            .join("qwen3-tokenizer")
            .join("tokenizer_config.json"),
        b"cfg",
    );
    write_old(models.join("asr").join("x-asr-bpe.vocab"), b"bpe");
    let stream = asset(Role::StreamEncoder);
    write_old(models.join("asr").join(local_name(stream)), b"stream");
    write_old(
        models
            .join("x-asr")
            .join("sherpa-onnx-x-asr-dir")
            .join("encoder.int8.onnx"),
        b"cache",
    );

    let store = Store::with_models_dir(dir.clone(), models.clone());
    assert_eq!(fs::read(store.path(asr)).unwrap(), b"sv");
    assert!(store.marker(asr).is_file());
    assert_eq!(fs::read(store.path(vad)).unwrap(), b"vad");
    assert_eq!(fs::read(store.path(qwen)).unwrap(), b"qw");
    assert_eq!(
        fs::read(store.qwen3_tokenizer_dir().join("vocab.json")).unwrap(),
        b"vocab"
    );
    assert_eq!(
        fs::read(store.qwen3_tokenizer_dir().join("tokenizer_config.json")).unwrap(),
        b"cfg"
    );
    assert_eq!(fs::read(store.bpe_vocab_path()).unwrap(), b"bpe");
    assert!(models
        .join("cache")
        .join("x-asr")
        .join("sherpa-onnx-x-asr-dir")
        .join("encoder.int8.onnx")
        .is_file());
    assert_eq!(fs::read(store.path(stream)).unwrap(), b"stream");
    assert!(!models.join("asr").exists());
    assert!(!models.join("asr").join("qwen3-tokenizer").exists());
    // A second Store open (migration runs again) must keep the new x-asr folder.
    let again = Store::with_models_dir(dir.clone(), models.clone());
    assert_eq!(fs::read(again.path(stream)).unwrap(), b"stream");
    assert_eq!(fs::read(again.path(asr)).unwrap(), b"sv");
    let _ = fs::remove_dir_all(&dir);
}
