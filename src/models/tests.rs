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
    assert_eq!(ASSETS.len(), 9);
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
    let leftover = store.models_dir().join("hf").join(UNUSED_HF_REPOS[0]);
    fs::create_dir_all(&leftover).unwrap();
    fs::write(leftover.join("encoder-epoch-99-avg-1.int8.onnx"), b"old").unwrap();
    let keep = store.models_dir().join("hf").join("someone__custom-model");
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
    assert_eq!(store.missing_for_dictation(false, true), 5);
    assert_eq!(Store::required_for_dictation(false, false).count(), 3);
    assert_eq!(Store::required_for_dictation(true, false).count(), 4);
    assert_eq!(Store::required_for_dictation(false, true).count(), 5);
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
