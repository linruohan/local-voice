use super::super::*;
use std::fs;

#[test]
fn loading_normalizes_legacy_variant_strings() {
    let mut dictionary = Dictionary::default();
    dictionary.entries.push(Entry {
        term: "json".to_string(),
        variants: vec!["杰森.jason".to_string(), "jason,杰森".to_string()],
        aliases: Vec::new(),
        hits: 0,
        last_used: 0,
        ignored: 0,
        auto: false,
        confirmed_at: 0,
    });
    dictionary.normalize_variants();
    let entry = dictionary.term("json").expect("term");
    assert_eq!(
        entry.variants,
        vec!["杰森".to_string(), "jason".to_string()]
    );
}

#[test]
fn merge_keeps_existing_terms() {
    let mut left = Dictionary::default();
    left.add_variant("JSON", "杰森");
    let mut right = Dictionary::default();
    right.add_variant("JSON", "杰生");
    right.add_alias("Redis", "瑞迪斯");
    assert!(left.merge_from(&right) >= 2);
    assert_eq!(left.correct("杰森"), "JSON");
    assert_eq!(left.correct("杰生"), "JSON");
    assert!(left.term("Redis").is_some());
    let mut replaced = Dictionary::default();
    replaced.add_term("旧词");
    replaced.auto_learn = true;
    assert_eq!(replaced.replace_from(&right), right.entries.len());
    assert!(replaced.term("旧词").is_none());
    assert!(replaced.auto_learn);
}

#[test]
fn auto_learn_defaults_off_and_keeps_saved_true() {
    assert!(!Dictionary::default().auto_learn);
    let omitted: Dictionary = serde_json::from_str(r#"{"entries":[]}"#).expect("json");
    assert!(!omitted.auto_learn);
    let saved: Dictionary =
        serde_json::from_str(r#"{"auto_learn":true,"entries":[]}"#).expect("json");
    assert!(saved.auto_learn);
}

#[test]
fn corrupt_dictionary_is_moved_aside() {
    let dir =
        std::env::temp_dir().join(format!("local-voice-dictionary-bad-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("dictionary.json");
    fs::write(&path, "{not json").expect("write");
    let (dictionary, problem) = Dictionary::load_reporting(&path);
    assert!(dictionary.entries.is_empty());
    assert!(problem.is_some());
    assert!(!path.exists());
    assert!(dir.join("dictionary.json.bad").exists());
    let _ = fs::remove_dir_all(&dir);
}
