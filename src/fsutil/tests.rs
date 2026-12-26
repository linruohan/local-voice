use super::*;

#[test]
fn write_atomic_replaces_existing_file() {
    let dir = std::env::temp_dir().join(format!("local-voice-atomic-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    fs::write(&path, b"old").unwrap();
    write_atomic(&path, b"new").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new");
    assert!(!tmp_path(&path).exists());
    let _ = fs::remove_dir_all(&dir);
}
