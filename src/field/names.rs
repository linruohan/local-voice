/// Names written just before a title, such as `秦海洋老师`.
pub fn titled_names(text: &str) -> Vec<String> {
    const TITLES: &[&str] = &["先生", "女士", "老师", "医生", "教授", "同学"];
    const SURNAMES: &str = "王李张刘陈杨黄赵周吴徐孙马胡朱郭何高林郑梁谢唐许韩曹邓彭萧曾覃秦";
    let chars: Vec<char> = text.chars().collect();
    let mut names = Vec::new();
    for index in 0..chars.len() {
        if !SURNAMES.contains(chars[index]) {
            continue;
        }
        for len in 2..=3 {
            if index + len > chars.len() {
                break;
            }
            let name: String = chars[index..index + len].iter().collect();
            if !name.chars().all(is_cjk_char) {
                break;
            }
            let rest: String = chars[index + len..].iter().take(2).collect();
            let titled = TITLES.iter().any(|title| rest.starts_with(title))
                || rest.starts_with("说：")
                || rest.starts_with("说:");
            if titled && !names.iter().any(|known| known == &name) {
                names.push(name);
            }
        }
    }
    names
}

pub fn ascii_terms(terms: &[String], limit: usize) -> Vec<String> {
    terms
        .iter()
        .filter(|term| term.chars().count() > 1 && term.chars().any(|ch| ch.is_ascii_alphabetic()))
        .take(limit)
        .cloned()
        .collect()
}

pub(super) fn is_cjk_char(ch: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&ch)
}

/// Dictionary terms that already appear in the nearby field text, plus titled names.
/// Closer mentions win: the last occurrence in the caret window ranks first.
pub fn context_terms(nearby: &str, terms: &[String], limit: usize) -> Vec<String> {
    let mut picked = titled_names(nearby);
    picked.truncate(limit);
    let folded = nearby.to_lowercase();
    let mut hits: Vec<(usize, String)> = Vec::new();
    for term in terms {
        if term.chars().count() < 2 || picked.iter().any(|known| known == term) {
            continue;
        }
        let key = term.to_lowercase();
        if let Some(at) = folded.rfind(&key) {
            hits.push((at, term.clone()));
        }
    }
    hits.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    for (_, term) in hits {
        if picked.len() >= limit {
            break;
        }
        if !picked.iter().any(|known| known == &term) {
            picked.push(term);
        }
    }
    picked
}
