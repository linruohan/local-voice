use super::super::diff::diff_changes;
use super::super::*;

#[test]
fn learns_a_homophone_replacement() {
    let mut dictionary = Dictionary::default();
    let first = dictionary.learn("把这个杰森存一下", "把这个 JSON 存一下");
    assert!(first.is_empty());
    assert_eq!(dictionary.correct("再把这个杰森拿来"), "再把这个杰森拿来");
    let changes = dictionary.learn("把这个杰森存一下", "把这个 JSON 存一下");
    assert_eq!(
        changes,
        vec![Change {
            from: "杰森".to_string(),
            to: "JSON".to_string()
        }]
    );
    assert_eq!(dictionary.correct("再把这个杰森拿来"), "再把这个JSON拿来");
}

#[test]
fn first_field_edit_records_hotword_alias_only() {
    let mut dictionary = Dictionary::default();
    let outcome = dictionary.learn_hotword_evidence("请问秦海阳来了", "请问秦海洋来了");
    assert!(outcome.applied.is_empty());
    assert_eq!(dictionary.correct("请问秦海阳来了"), "请问秦海阳来了");
    assert!(dictionary
        .hotword_terms()
        .iter()
        .any(|term| term == "秦海洋" || term == "秦海阳"));
    let second = dictionary.learn_hotword_evidence("请问秦海阳来了", "请问秦海洋来了");
    assert_eq!(second.applied.len(), 1);
    assert_eq!(dictionary.correct("请问秦海阳来了"), "请问秦海洋来了");
    assert!(dictionary.undo_auto_term("秦海洋") || dictionary.undo_auto_term("秦海阳"));
}

#[test]
fn han_english_name_needs_two_same_app_sights() {
    let mut dictionary = Dictionary::default();
    let first =
        dictionary.learn_hotword_evidence_in("正在用希罗测试", "正在用Hero测试", "notepad.exe");
    assert!(first.applied.is_empty());
    assert!(dictionary.term("Hero").is_none());
    assert_eq!(dictionary.correct("正在用希罗测试"), "正在用希罗测试");
    let other =
        dictionary.learn_hotword_evidence_in("正在用希罗测试", "正在用Hero测试", "word.exe");
    assert!(other.applied.is_empty());
    assert!(dictionary.term("Hero").is_none());
    let second =
        dictionary.learn_hotword_evidence_in("正在用希罗测试", "正在用Hero测试", "notepad.exe");
    assert!(second.applied.is_empty());
    assert_eq!(dictionary.correct("正在用希罗测试"), "正在用希罗测试");
    assert!(dictionary
        .hotword_terms()
        .iter()
        .any(|term| term == "Hero" || term == "希罗"));
    assert!(dictionary.undo_auto_term("Hero"));
    assert!(dictionary.term("Hero").is_none());
}

#[test]
fn stale_auto_terms_leave_hotword_list() {
    let mut dictionary = Dictionary::default();
    dictionary.add_term("旧自动词");
    if let Some(entry) = dictionary
        .entries
        .iter_mut()
        .find(|entry| entry.term == "旧自动词")
    {
        entry.auto = true;
        entry.last_used = 1;
    }
    assert!(!dictionary
        .hotword_terms()
        .iter()
        .any(|term| term == "旧自动词"));
    dictionary.add_term("手动词");
    assert!(dictionary
        .hotword_terms()
        .iter()
        .any(|term| term == "手动词"));
}

#[test]
fn learn_reports_known_changes_separately() {
    let mut dictionary = Dictionary::default();
    let heard = "这是一个jason文件";
    let corrected = "这是一个JSON文件";
    let first = dictionary.learn_outcome(heard, corrected);
    assert!(first.applied.is_empty());
    assert_eq!(first.pending.len(), 1);
    assert!(first.known.is_empty());

    let second = dictionary.learn_outcome(heard, corrected);
    assert_eq!(second.applied.len(), 1);
    assert!(second.known.is_empty());

    let third = dictionary.learn_outcome(heard, corrected);
    assert!(third.applied.is_empty());
    assert_eq!(third.known.len(), 1);
    assert_eq!(third.known[0].from, "jason");
    assert_eq!(third.known[0].to, "JSON");
}

#[test]
fn one_character_and_function_words_stay_pending() {
    let mut dictionary = Dictionary::default();
    let first = dictionary.learn_outcome("把这个的存一下", "把这个地存一下");
    assert!(first.applied.is_empty());
    let second = dictionary.learn_outcome("把这个的存一下", "把这个地存一下");
    assert!(second.applied.is_empty());
    assert_eq!(dictionary.correct("把这个的存一下"), "把这个的存一下");
    assert!(dictionary.add_variant("地", "的"));
    assert_eq!(dictionary.correct("把这个的存一下"), "把这个地存一下");
}

#[test]
fn undoing_a_confirmed_replacement_drops_the_variant() {
    let mut dictionary = Dictionary::default();
    dictionary.add_variant("JSON", "jason");
    let outcome = dictionary.learn_outcome("这是一个JSON文件", "这是一个jason文件");
    assert_eq!(outcome.undone.len(), 1);
    assert_eq!(dictionary.correct("jason"), "jason");
}

#[test]
fn meaning_changes_and_particle_edges_stay_out_of_rules() {
    let mut dictionary = Dictionary::default();
    let numbers = dictionary.learn_outcome("下午三点开会", "下午四点开会");
    assert!(numbers.pending.is_empty());
    assert!(numbers.applied.is_empty());
    let first = dictionary.learn_outcome("把请的留下", "把请地留下");
    assert_eq!(first.pending.len(), 1);
    let second = dictionary.learn_outcome("把请的留下", "把请地留下");
    assert!(second.applied.is_empty());
    assert_eq!(dictionary.correct("把请的留下"), "把请的留下");
}

#[test]
fn short_han_edits_expand_to_the_surrounding_word() {
    let changes = diff_changes("干饭三剑客", "干饭三健客");
    assert_eq!(
        changes,
        vec![Change {
            from: "剑客".to_string(),
            to: "健客".to_string()
        }]
    );
}

#[test]
fn diff_finds_the_edit_inside_a_long_context() {
    let context = "今天天气不错我们下午三点开会".repeat(80);
    let heard = format!("{context}把这个杰森存一下{context}");
    let corrected = format!("{context}把这个 JSON 存一下{context}");
    assert_eq!(
        diff_changes(&heard, &corrected),
        vec![Change {
            from: "杰森".to_string(),
            to: "JSON".to_string()
        }]
    );
}

#[test]
fn spelled_letter_rewrites_are_not_learned() {
    let mut dictionary = Dictionary::default();
    let outcome = dictionary.learn_outcome("我用 H T M L 写页面", "我用 HTML 写页面");
    assert!(outcome.pending.is_empty());
    assert!(outcome.applied.is_empty());
    assert!(dictionary.pending.is_empty());
}
