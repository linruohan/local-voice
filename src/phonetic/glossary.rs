/// Common tech terms and the Chinese spellings speech models often emit.
pub const BUILTIN_GLOSSARY: &[(&str, &[&str])] = &[
    ("Redis", &["瑞迪斯", "瑞迪思", "雷迪斯"]),
    ("GitHub", &["吉特哈布"]),
    ("Docker", &["道客", "多克"]),
    ("Kubernetes", &["库伯内提斯", "库伯耐提斯"]),
    ("Python", &["派森", "派松"]),
    ("Linux", &["利纳克斯", "里纳克斯"]),
    ("Nginx", &["恩静克斯", "恩金克斯"]),
    ("Claude", &["克劳德", "克劳帝"]),
    ("Gemini", &["杰米尼", "吉米尼"]),
    ("Android", &["安卓"]),
    ("Windows", &["温都斯", "温豆丝"]),
];

pub fn builtin_hotwords() -> Vec<String> {
    let mut words = Vec::new();
    for (term, aliases) in BUILTIN_GLOSSARY {
        words.push((*term).to_string());
        for alias in *aliases {
            let alias = alias.trim();
            if alias.chars().count() > 1 {
                words.push(alias.to_string());
            }
        }
    }
    words
}

pub fn builtin_pairs() -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for (term, aliases) in BUILTIN_GLOSSARY {
        for alias in *aliases {
            let alias = alias.trim();
            if alias.chars().count() > 1 {
                pairs.push((alias.to_string(), (*term).to_string()));
            }
        }
    }
    pairs
}
