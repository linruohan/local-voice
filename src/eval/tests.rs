use super::*;

#[test]
fn builtin_negatives_are_not_rewritten() {
    let report = run(
        &builtin_cases(),
        &Dictionary::default(),
        &PolishOptions::default(),
    );
    let failed: Vec<_> = report
        .cases
        .iter()
        .filter(|case| !case.ok)
        .map(|case| format!("{} => {} (expected {})", case.raw, case.got, case.expected))
        .collect();
    assert!(failed.is_empty(), "eval mismatches:\n{}", failed.join("\n"));
    assert_eq!(report.false_rewrites, 0);
    assert!(report.negatives >= 8);
}

#[test]
fn hotword_counts_stay_numeric() {
    let targets = vec!["Monday".to_string(), "礼拜二".to_string()];
    let distractors = vec!["money".to_string()];
    let report = hotword_report(
        "see you monday",
        "see you Monday 礼拜二",
        "see you money",
        &targets,
        &distractors,
    );
    assert_eq!(report.arms[0].target_hits, 1);
    assert_eq!(report.arms[1].target_hits, 2);
    assert_eq!(report.arms[2].distractor_hits, 1);
    assert!(report.arms[1].changed);
    assert!(!contains_term("Mondays", "Monday"));
}

#[test]
fn eval_pairs_keep_short_letter_words() {
    assert!(eval_pair_ok("杰森", "JSON"));
    assert!(!eval_pair_ok("a", "b"));
    assert!(!eval_pair_ok("请打开剑客模式。", "请打开健客模式。"));
}

#[test]
fn eval_jsonl_pairs_become_polish_cases() {
    let dir = std::env::temp_dir().join(format!("local-voice-eval-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("eval_cases.jsonl");
    std::fs::write(
        &path,
        "{\"from\":\"杰森\",\"to\":\"JSON\",\"undone\":false}\n{\"from\":\"杰森\",\"to\":\"JSON\",\"undone\":true}\n",
    )
    .unwrap();
    let cases = load_eval_cases(&path).unwrap();
    assert_eq!(cases.len(), 2);
    assert_eq!(cases[0].raw, "杰森");
    assert_eq!(cases[0].expected, "JSON");
    assert!(!cases[0].negative);
    assert_eq!(cases[1].expected, "杰森");
    assert!(cases[1].negative);
    let mut dictionary = Dictionary::default();
    let live = retain_live_eval_cases(cases.clone(), &dictionary);
    assert_eq!(live.len(), 1);
    assert!(live[0].negative);
    dictionary.add_variant("JSON", "杰森");
    let live = retain_live_eval_cases(cases, &dictionary);
    assert_eq!(live.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}
