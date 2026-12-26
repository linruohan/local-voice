use super::*;

#[test]
fn joins_known_spelled_letters() {
    assert_eq!(
        join("我用 H T M L 写页面", "known", &[]),
        "我用 HTML 写页面"
    );
    assert_eq!(
        join("调用 A P I 返回 S N", "known", &[]),
        "调用 API 返回 S N"
    );
    assert_eq!(join("打开 P D F 文件", "known", &[]), "打开 PDF 文件");
    assert_eq!(join("连接 W I F I", "known", &[]), "连接 WiFi");
    assert_eq!(join("用 G I T H U B", "known", &[]), "用 GitHub");
}

#[test]
fn unknown_runs_stay_unless_always() {
    assert_eq!(join("X Y Z 三个未知", "known", &[]), "X Y Z 三个未知");
    assert_eq!(join("A B 选项", "known", &[]), "A B 选项");
    assert_eq!(join("X Y Z 三个未知", "always", &[]), "XYZ 三个未知");
    assert_eq!(join("A B 选项", "always", &[]), "AB 选项");
    assert_eq!(
        join("我用 H T M L 写页面", "off", &[]),
        "我用 H T M L 写页面"
    );
}

#[test]
fn hotwords_include_glossary_and_extra_terms() {
    let words = hotwords(&["Kubernetes".to_string(), "A".to_string()]);
    assert!(words.iter().any(|word| word == "HTML"));
    assert!(words.iter().any(|word| word == "GitHub"));
    assert!(words.iter().any(|word| word == "Kubernetes"));
    assert!(!words.iter().any(|word| word == "A"));
    let again = hotwords(&["Kubernetes".to_string(), "A".to_string()]);
    assert_eq!(words, again);
    let other = hotwords(&["Redis".to_string()]);
    assert!(other.iter().any(|word| word == "Redis"));
    assert!(!other.iter().any(|word| word == "Kubernetes"));
}

#[test]
fn extra_words_extend_the_table() {
    assert_eq!(
        join("用 K V M 跑虚拟机", "known", &["KVM".to_string()]),
        "用 KVM 跑虚拟机"
    );
    assert_eq!(
        join("Please open the HTML file", "known", &[]),
        "Please open the HTML file"
    );
    assert_eq!(join("H.T.M.L", "known", &[]), "H.T.M.L");
}

#[test]
fn spaced_uppercase_joins_without_touching_mixed_case() {
    assert_eq!(join_spaced_uppercase("X Y Z 三个未知"), "XYZ 三个未知");
    assert_eq!(join_spaced_uppercase("A B c"), "A B c");
    assert_eq!(
        join_spaced_uppercase("Please open the HTML file"),
        "Please open the HTML file"
    );
}

#[test]
fn preview_keeps_a_trailing_spelled_run_open() {
    assert_eq!(join_preview("我用 H T M L", "known", &[]), "我用 H T M L");
    assert_eq!(join("我用 H T M L", "known", &[]), "我用 HTML");
    assert_eq!(
        join_preview("我用 H T M L 写页面", "known", &[]),
        "我用 HTML 写页面"
    );
    assert_eq!(join_spaced_uppercase_preview("看 X Y Z"), "看 X Y Z");
    assert_eq!(join_spaced_uppercase("看 X Y Z"), "看 XYZ");
}

#[test]
fn abbreviation_pair_detects_spelled_letters() {
    assert!(abbreviation_pair("H T M L", "HTML"));
    assert!(abbreviation_pair("w i f i", "WiFi"));
    assert!(!abbreviation_pair("HTML", "HTML"));
    assert!(!abbreviation_pair("H T M L", "HyperText"));
    assert!(!abbreviation_pair("杰森", "JSON"));
}
