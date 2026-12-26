use super::*;

#[test]
fn installed_bpe_model_writes_vocab() {
    let model = dirs_model();
    let Some(model) = model else {
        return;
    };
    let vocab = std::env::temp_dir().join(format!("local-voice-bpe-{}.vocab", std::process::id()));
    write_vocab(&model, &vocab).expect("write vocab");
    let text = fs::read_to_string(&vocab).expect("read vocab");
    let _ = fs::remove_file(&vocab);
    assert!(text.lines().count() > 100);
    assert!(text.contains('\t'));
}

fn dirs_model() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("APPDATA")?;
    let store = crate::models::Store::with_models_dir(
        std::path::PathBuf::from(&home).join("local-voice"),
        std::path::PathBuf::from(home)
            .join("local-voice")
            .join("models"),
    );
    let installed = store.path(crate::models::asset(crate::models::Role::StreamBpe));
    if installed.is_file() {
        return Some(installed);
    }
    None
}
