use super::*;

#[test]
fn longest_literal_wins_and_spaces_stay() {
    let rules = vec![
        ("百分号".to_string(), "%".to_string()),
        ("百分之".to_string(), "%".to_string()),
    ];
    assert_eq!(apply("完成了百分之十六", &rules), "完成了%十六");
    assert_eq!(
        apply("A 杠 B", &[(" 杠 ".to_string(), "-".to_string())]),
        "A-B"
    );
}
