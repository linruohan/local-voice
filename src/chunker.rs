pub const WINDOW_SECONDS: f32 = 28.0;
pub const OVERLAP_SECONDS: f32 = 10.0;
pub const ENERGY_WINDOW_SECONDS: f32 = 0.2;
pub const ENERGY_STEP_SECONDS: f32 = 0.02;
pub const MIN_WINDOW_SAMPLES: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub fn split(samples: &[f32], sample_rate: usize) -> Vec<Span> {
    if samples.is_empty() || sample_rate == 0 {
        return Vec::new();
    }

    let window = ((WINDOW_SECONDS * sample_rate as f32).round() as usize).max(MIN_WINDOW_SAMPLES);
    let overlap = (OVERLAP_SECONDS * sample_rate as f32).round() as usize;

    let mut spans = Vec::new();
    let mut cursor = 0usize;

    while samples.len() - cursor > window {
        let search_start = cursor + window - overlap.min(window);
        let search_end = cursor + window;
        let split_at = quietest_point(samples, sample_rate, search_start, search_end);
        spans.push(Span {
            start: cursor,
            end: split_at,
        });
        cursor = split_at;
    }

    spans.push(Span {
        start: cursor,
        end: samples.len(),
    });
    spans
}

fn quietest_point(samples: &[f32], sample_rate: usize, low: usize, high: usize) -> usize {
    let window = ((ENERGY_WINDOW_SECONDS * sample_rate as f32).round() as usize).max(1);
    let step = ((ENERGY_STEP_SECONDS * sample_rate as f32).round() as usize).max(1);
    let lower = low.min(samples.len());
    let upper = high.min(samples.len());

    let mut cut = upper;
    let mut cursor = lower;
    if cursor + window > upper {
        return cut.max(lower).min(upper);
    }

    let mut energy = 0.0f32;
    for value in &samples[cursor..cursor + window] {
        energy += value * value;
    }
    let mut best = energy;
    cut = cursor + window / 2;
    cursor += step;

    while cursor + window <= upper {
        let leaving = cursor - step;
        for value in &samples[leaving..cursor] {
            energy -= value * value;
        }
        let entering = cursor + window - step;
        for value in &samples[entering..cursor + window] {
            energy += value * value;
        }
        if energy <= best {
            best = energy;
            cut = cursor + window / 2;
        }
        cursor += step;
    }

    cut.max(lower).min(upper)
}

fn is_cjk(value: char) -> bool {
    matches!(value as u32,
        0x3000..=0x303F
        | 0x3040..=0x30FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xAC00..=0xD7AF
        | 0xFF00..=0xFFEF
    )
}

fn is_join_punct(value: char) -> bool {
    is_cjk_punct(value) || matches!(value, ',' | '.' | '!' | '?' | ';' | ':')
}

fn is_cjk_punct(value: char) -> bool {
    matches!(value, '，' | '。' | '！' | '？' | '、' | '；' | '：')
}

pub fn join_pieces(pieces: &[String]) -> String {
    let capacity = pieces.iter().map(|piece| piece.len()).sum::<usize>() + pieces.len();
    let mut out = String::with_capacity(capacity);

    for piece in pieces {
        let trimmed = piece.trim();
        if trimmed.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str(trimmed);
            continue;
        }

        let mut rest = trimmed;
        // Adjacent windows often both emit the sentence stop that sits on
        // the cut, which showed up as "流程。。第二段" on long files.
        while let (Some(left), Some(right)) = (out.chars().last(), rest.chars().next()) {
            if left == right && is_join_punct(left) {
                rest = rest[right.len_utf8()..].trim_start();
            } else {
                break;
            }
        }
        if rest.is_empty() {
            continue;
        }

        let needs_space = match (out.chars().last(), rest.chars().next()) {
            (Some(left), Some(right)) => !is_cjk(left) && !is_cjk(right),
            _ => false,
        };
        if needs_space {
            out.push(' ');
        }
        out.push_str(rest);
    }

    out
}

pub fn clean_text(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(open) = rest.find("<|") {
        stripped.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        match after_open.find("|>") {
            Some(close) => rest = &after_open[close + 2..],
            None => {
                rest = "";
                break;
            }
        }
    }
    stripped.push_str(rest);

    let mut collapsed = String::with_capacity(stripped.len());
    let mut last_space = false;
    let mut last_punct = None;
    for value in stripped.chars() {
        if value.is_whitespace() {
            if !last_space {
                collapsed.push(' ');
                last_space = true;
            }
            last_punct = None;
        } else if is_cjk_punct(value) && last_punct == Some(value) {
            continue;
        } else {
            collapsed.push(value);
            last_space = false;
            last_punct = if is_cjk_punct(value) {
                Some(value)
            } else {
                None
            };
        }
    }

    let trimmed = collapsed.trim();
    if trimmed.len() == collapsed.len() {
        collapsed
    } else {
        trimmed.to_string()
    }
}

pub fn normalize_language(language: &str) -> Option<String> {
    let value = language.trim().to_ascii_lowercase();
    if value.is_empty() || value == "auto" {
        return None;
    }
    let head = value.split(['-', '_']).next().unwrap_or("").to_string();
    match head.as_str() {
        "zh" | "en" | "ja" | "ko" | "yue" => Some(head),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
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
}
