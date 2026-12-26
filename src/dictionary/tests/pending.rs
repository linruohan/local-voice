use super::super::*;

#[test]
fn pending_corrections_become_hotwords_until_they_expire() {
    let mut dictionary = Dictionary::default();
    dictionary.learn_outcome("把这个杰森存一下", "把这个 JSON 存一下");
    let words = dictionary.hotword_terms();
    assert!(words.iter().any(|word| word == "JSON"));
    assert!(words.iter().any(|word| word == "杰森"));
    dictionary.pending[0].seen_at = 1;
    dictionary.prune_stale_pending();
    assert!(dictionary.pending.is_empty());
    let words = dictionary.hotword_terms();
    assert!(!words.iter().any(|word| word == "杰森"));
    assert!(!words.iter().any(|word| word == "JSON"));
}

#[test]
fn pending_can_be_confirmed_or_forgotten() {
    let mut dictionary = Dictionary::default();
    dictionary.learn_outcome("把这个杰森存一下", "把这个 JSON 存一下");
    assert!(dictionary.confirm_pending("杰森", "JSON"));
    assert_eq!(dictionary.correct("杰森"), "JSON");
    assert!(dictionary.forget_variant("杰森"));
    assert_eq!(dictionary.correct("杰森"), "杰森");
}

#[test]
fn stale_auto_rules_drop_back_to_pending() {
    let mut dictionary = Dictionary::default();
    dictionary.add_term("秦海洋");
    if let Some(entry) = dictionary
        .entries
        .iter_mut()
        .find(|entry| entry.term == "秦海洋")
    {
        entry.auto = true;
        entry.variants.push("秦海阳".to_string());
        entry.confirmed_at = 1;
        entry.last_used = 1;
    }
    dictionary.demote_stale_auto_rules();
    assert_eq!(dictionary.correct("请问秦海阳来了"), "请问秦海阳来了");
    assert!(dictionary
        .pending
        .iter()
        .any(|item| item.from == "秦海阳" && item.to == "秦海洋"));
}
