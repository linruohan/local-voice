use std::path::Path;

use local_voice::config::{settings_path, Settings};
use local_voice::dictionary::Dictionary;
use local_voice::models::{asset, Role};

pub(crate) fn load_settings(home: &Path) -> Settings {
    let (settings, problem) = Settings::load_reporting(&settings_path(home));
    if let Some(problem) = problem {
        eprintln!("warning: {problem}");
    }
    settings
}

pub(crate) fn load_dictionary(home: &Path) -> Dictionary {
    let (dictionary, problem) = Dictionary::load_reporting(&Dictionary::path_in(home));
    if let Some(problem) = problem {
        eprintln!("warning: {problem}");
    }
    dictionary
}

pub(crate) fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn download_progress(name: &str, done: u64, total: u64) -> String {
    if total > 0 {
        let percent = done as f64 * 100.0 / total as f64;
        format!(
            "{name:<44} {percent:>6.1}%  {}/{}",
            human_bytes(done),
            human_bytes(total)
        )
    } else {
        format!("{name:<44}         {}", human_bytes(done))
    }
}

pub(crate) fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[allow(dead_code)]
pub(crate) fn describe_asset(role: Role) -> String {
    asset(role).file.to_string()
}
