use super::super::*;

#[test]
fn applies_longest_variant_and_respects_word_boundaries() {
    let mut dictionary = Dictionary::default();
    dictionary.add_variant("Kubernetes", "库伯内提斯");
    dictionary.add_variant("JSON", "杰森");
    dictionary.add_variant("JSON", "json");
    assert_eq!(dictionary.correct("库伯内提斯和杰森"), "Kubernetes和JSON");
    assert_eq!(dictionary.correct("jsonx 不动"), "jsonx 不动");
    assert_eq!(dictionary.correct("用 json 吧"), "用 JSON 吧");
}

#[test]
fn compiled_index_refreshes_after_mutations() {
    // The correction index is cached; mutations must invalidate it.
    let mut dictionary = Dictionary::default();
    assert_eq!(dictionary.correct("jason"), "jason");
    dictionary.add_variant("JSON", "jason");
    assert_eq!(dictionary.correct("jason"), "JSON");
    // A clone starts from the same content but must rebuild its own index.
    let cloned = dictionary.clone();
    assert_eq!(cloned.correct("这是jason"), "这是JSON");
    dictionary.remove("JSON");
    assert_eq!(dictionary.correct("jason"), "jason");
    // The clone keeps its own content; removing above must not affect it.
    assert_eq!(cloned.correct("jason"), "JSON");
    dictionary.add_variant("JSON", "jason");
    dictionary.clear();
    assert_eq!(dictionary.correct("jason"), "jason");
}

#[test]
fn longest_variant_wins_when_prefixes_share_a_start() {
    let mut dictionary = Dictionary::default();
    dictionary.add_variant("短", "错");
    dictionary.add_variant("长短", "错写");
    dictionary.add_variant("JSON", "jason");
    dictionary.add_variant("JSONFile", "jasonfile");
    assert_eq!(dictionary.correct("错写和jasonfile"), "长短和JSONFile");
    assert_eq!(dictionary.correct("错和jason"), "短和JSON");
}

#[test]
fn clone_reuses_compiled_corrections_until_mutated() {
    let mut dictionary = Dictionary::default();
    dictionary.add_variant("JSON", "jason");
    let cloned = dictionary.clone();
    assert_eq!(cloned.correct("jason"), "JSON");
    dictionary.add_variant("Rust", "拉斯特");
    assert_eq!(dictionary.correct("拉斯特"), "Rust");
    assert_eq!(cloned.correct("拉斯特"), "拉斯特");
}

#[test]
fn corrects_english_glued_to_cjk() {
    // SenseVoice often emits English words without surrounding spaces.
    let mut dictionary = Dictionary::default();
    dictionary.add_variant("JSON", "jason");
    dictionary.add_variant("Rust", "拉斯特");
    assert_eq!(dictionary.correct("这是一个jason文件"), "这是一个JSON文件");
    assert_eq!(dictionary.correct("用jason吧"), "用JSON吧");
    assert_eq!(dictionary.correct("这是jasonx文件"), "这是jasonx文件");
}
