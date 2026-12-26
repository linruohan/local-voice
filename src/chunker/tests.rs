use super::*;

#[test]
fn joins_latin_with_space_and_cjk_without() {
    assert_eq!(
        join_pieces(&["hello".into(), "world".into()]),
        "hello world"
    );
    assert_eq!(join_pieces(&["你好".into(), "世界".into()]), "你好世界");
    assert_eq!(join_pieces(&["你好".into(), "Rust".into()]), "你好Rust");
    assert_eq!(join_pieces(&["Rust".into(), "很好".into()]), "Rust很好");
    assert_eq!(
        join_pieces(&[
            "我们讨论离线语音识别的流程。".into(),
            "。第二段，模型在本地运行。".into()
        ]),
        "我们讨论离线语音识别的流程。第二段，模型在本地运行。"
    );
    assert_eq!(
        join_pieces(&["hello.".into(), ". world".into()]),
        "hello. world"
    );
}

#[test]
fn strips_sensevoice_tags() {
    assert_eq!(
        clean_text("<|zh|><|NEUTRAL|><|Speech|><|withitn|>今天天气不错"),
        "今天天气不错"
    );
    assert_eq!(clean_text("  a   b  "), "a b");
    assert_eq!(
        clean_text("我们讨论离线语音识别的流程。。第二段"),
        "我们讨论离线语音识别的流程。第二段"
    );
    assert_eq!(clean_text("wait..."), "wait...");
}

#[test]
fn splits_long_audio_within_search_window() {
    let sample_rate = 16_000usize;
    let samples = vec![0.5f32; sample_rate * 70];
    let spans = split(&samples, sample_rate);
    assert_eq!(spans.len(), 3);
    assert_eq!(spans[0].start, 0);
    assert!(spans[0].end > sample_rate * 18 && spans[0].end <= sample_rate * 28);
    assert_eq!(spans[2].end, samples.len());
    for pair in spans.windows(2) {
        assert_eq!(pair[0].end, pair[1].start);
    }
}

#[test]
fn normalizes_languages() {
    assert_eq!(normalize_language("zh-CN"), Some("zh".to_string()));
    assert_eq!(normalize_language("auto"), None);
    assert_eq!(normalize_language("de"), None);
}
