use super::super::*;

#[test]
fn aliases_suggest_without_rewriting() {
    let mut dictionary = Dictionary::default();
    assert!(dictionary.add_alias("秦海洋", "秦海阳"));
    assert_eq!(dictionary.correct("秦海阳来了"), "秦海阳来了");
    assert_eq!(
        dictionary.suggest("秦海阳", "前文提到秦海洋", 5),
        vec!["秦海洋".to_string()]
    );
    assert!(dictionary.add_alias("Redis", "瑞迪斯"));
    assert_eq!(dictionary.correct("请打开瑞迪思"), "请打开瑞迪思");
    assert!(dictionary
        .suggest("瑞迪思", "", 5)
        .iter()
        .any(|term| term == "Redis"));
    assert!(dictionary
        .hotword_terms()
        .iter()
        .any(|word| word == "秦海阳"));
}

#[test]
fn nearby_suggestions_prefer_frequent_terms() {
    let mut dictionary = Dictionary::default();
    dictionary.add_term("Redis");
    dictionary.add_term("JSON");
    if let Some(entry) = dictionary
        .entries
        .iter_mut()
        .find(|entry| entry.term == "JSON")
    {
        entry.hits = 4;
    }
    let picked = dictionary.suggest("错词", "附近有 Redis 和 JSON", 2);
    assert_eq!(picked, vec!["JSON".to_string(), "Redis".to_string()]);
    if let Some(entry) = dictionary
        .entries
        .iter_mut()
        .find(|entry| entry.term == "JSON")
    {
        entry.ignored = 3;
    }
    let picked = dictionary.suggest("错词", "附近有 Redis 和 JSON", 2);
    assert_eq!(picked, vec!["Redis".to_string()]);
}

#[test]
fn tail_variant_finds_a_known_wrong_spelling() {
    let mut dictionary = Dictionary::default();
    dictionary.add_variant("JSON", "杰森");
    assert_eq!(
        dictionary.find_tail_variant("把这个杰森"),
        Some(("杰森".to_string(), "JSON".to_string()))
    );
    assert!(dictionary
        .find_tail_variant("杰森后面还有很多很多字要说完才结束并且继续往下写一段更长的话")
        .is_none());
}
