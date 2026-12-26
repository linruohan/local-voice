use super::super::*;

#[test]
fn ignores_noise_and_duplicates() {
    let mut dictionary = Dictionary::default();
    assert!(dictionary.learn("一样的话", "一样的话").is_empty());
    assert!(!dictionary.add_variant("A", "A"));
    assert!(dictionary.add_variant("OpenAI", "欧朋"));
    assert!(!dictionary.add_variant("OpenAI", "欧朋"));
    assert_eq!(dictionary.variant_count(), 1);
}

#[test]
fn add_variants_splits_comma_separated_input() {
    let mut dictionary = Dictionary::default();
    assert_eq!(dictionary.add_variants("JSON", "杰森，jason、JASON"), 2);
    let entry = dictionary.term("JSON").expect("term");
    assert_eq!(
        entry.variants,
        vec!["杰森".to_string(), "jason".to_string()]
    );
}

#[test]
fn disabled_dictionary_passes_text_through() {
    let mut dictionary = Dictionary::default();
    dictionary.add_variant("Rust", "拉斯特");
    dictionary.enabled = false;
    assert_eq!(dictionary.correct("拉斯特很好"), "拉斯特很好");
}

#[test]
fn spaced_separator_matches_between_ascii() {
    let mut dictionary = Dictionary::default();
    assert!(dictionary.add_variant("-", " 杠 "));
    assert_eq!(dictionary.correct("A 杠 B"), "A-B");
    assert_eq!(dictionary.correct("A杠B"), "A-B");
    assert_eq!(dictionary.correct("杠杆"), "杠杆");
}

#[test]
fn variant_can_move_to_another_term() {
    let mut dictionary = Dictionary::default();
    dictionary.add_variant("JSON", "杰森");
    assert_eq!(dictionary.variant_owner("杰森"), Some("JSON"));
    assert!(dictionary.move_variant("杰森", "JS"));
    assert_eq!(dictionary.variant_owner("杰森"), Some("JS"));
    assert_eq!(dictionary.correct("杰森"), "JS");
}

#[test]
fn replace_variants_rewrites_the_saved_spellings() {
    let mut dictionary = Dictionary::default();
    dictionary.add_variant("JSON", "杰森");
    dictionary.add_variant("JSON", "杰生");
    assert!(dictionary.replace_variants("JSON", "杰森，json"));
    assert_eq!(dictionary.correct("杰森"), "JSON");
    assert_eq!(dictionary.correct("杰生"), "杰生");
    assert_eq!(dictionary.correct("json"), "JSON");
}
