use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

pub(super) const GLOSSARY: &[&str] = &[
    "AI", "API", "APP", "ASCII", "BIOS", "CDN", "CLI", "CPU", "CSV", "CSS", "DB", "DNS", "DVD",
    "ERP", "FAQ", "FTP", "GB", "GIF", "GPU", "GUI", "HDD", "HDMI", "HTML", "HTTP", "HTTPS", "IDE",
    "ID", "IO", "IP", "IT", "JSON", "JPG", "KB", "KVM", "LAN", "LLM", "MAC", "MB", "MP3", "MP4",
    "NAT", "NDA", "OCR", "OK", "OS", "PC", "PDF", "PHP", "PNG", "PPT", "QA", "RAM", "REST", "ROM",
    "RSS", "SDK", "SEO", "SIM", "SQL", "SSD", "SSH", "SSL", "TB", "TCP", "TLS", "TV", "UI", "UML",
    "URI", "URL", "USB", "UTF", "UUID", "UX", "VR", "VPS", "VPN", "WAN", "WIFI", "XLS", "XML",
    "YAML", "ZIP",
];

pub(super) const MIXED: &[(&str, &str)] = &[
    ("wifi", "WiFi"),
    ("macos", "macOS"),
    ("github", "GitHub"),
    ("iphone", "iPhone"),
    ("ipad", "iPad"),
    ("ios", "iOS"),
    ("npm", "npm"),
    ("markdown", "Markdown"),
];

/// Glossary spellings offered to the streaming decoder as hotwords.
pub fn hotwords(extra: &[String]) -> Vec<String> {
    HOTWORDS.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(cache) = slot.as_ref() {
            if cache.extra == extra {
                return cache.words.clone();
            }
        }
        let words = build_hotwords(extra);
        *slot = Some(HotwordCache {
            extra: extra.to_vec(),
            words: words.clone(),
        });
        words
    })
}

fn build_hotwords(extra: &[String]) -> Vec<String> {
    let mut words: Vec<String> = GLOSSARY.iter().map(|word| (*word).to_string()).collect();
    for (_, written) in MIXED {
        words.push((*written).to_string());
    }
    for word in extra {
        let trimmed = word.trim();
        if trimmed.chars().count() > 1 {
            words.push(trimmed.to_string());
        }
    }
    words.sort();
    words.dedup();
    words
}

/// A cached lowercase → canonical spelling table and the extra words it was
/// built from.
struct TableCache {
    extra: Vec<String>,
    table: Arc<HashMap<String, String>>,
}

/// A cached hotword list and the extra words it was built from.
struct HotwordCache {
    extra: Vec<String>,
    words: Vec<String>,
}

thread_local! {
    static TABLE: RefCell<Option<TableCache>> = const { RefCell::new(None) };
    static HOTWORDS: RefCell<Option<HotwordCache>> = const { RefCell::new(None) };
}

pub(super) fn cached_table(extra: &[String]) -> Arc<HashMap<String, String>> {
    TABLE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(cache) = slot.as_ref() {
            if cache.extra == extra {
                return Arc::clone(&cache.table);
            }
        }
        let table = Arc::new(canonical_table(extra));
        *slot = Some(TableCache {
            extra: extra.to_vec(),
            table: Arc::clone(&table),
        });
        table
    })
}

pub(super) fn canonical_table(extra: &[String]) -> HashMap<String, String> {
    let mut table = HashMap::new();
    for word in GLOSSARY {
        table.insert(word.to_ascii_lowercase(), (*word).to_string());
    }
    for (key, written) in MIXED {
        table.insert((*key).to_string(), (*written).to_string());
    }
    for word in extra {
        let trimmed = word.trim();
        if trimmed.len() > 1 && trimmed.chars().all(|ch| ch.is_ascii_alphabetic()) {
            table.insert(trimmed.to_ascii_lowercase(), trimmed.to_string());
        }
    }
    table
}
