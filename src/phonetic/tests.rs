use super::*;

#[test]
fn unseen_homophone_recalls_the_learned_term() {
    assert_eq!(reading("瑞迪斯"), reading("瑞迪思"));
    assert!(same_sound("瑞迪斯", "瑞迪思"));
    let hits = recall(
        "请打开瑞迪思",
        &[("瑞迪斯".to_string(), "Redis".to_string())],
        3,
    );
    assert_eq!(hits, vec![("瑞迪思".to_string(), "Redis".to_string())]);
}

#[test]
fn ordinary_words_stay_unmatched() {
    let hits = recall(
        "今天天气不错",
        &[("瑞迪斯".to_string(), "Redis".to_string())],
        3,
    );
    assert!(hits.is_empty());
}
