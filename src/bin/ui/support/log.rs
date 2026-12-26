use std::path::PathBuf;

pub(crate) fn log_line(home: &std::path::Path, message: &str) {
    use std::io::Write;
    use std::sync::Mutex;

    const MAX_LOG_BYTES: u64 = 512 * 1024;
    static LOG: Mutex<Option<(PathBuf, std::fs::File, u64)>> = Mutex::new(None);

    let path = home.join("app.log");
    let mut slot = LOG.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let line = format!("[{}] {message}\n", timestamp());
    let oversized = slot
        .as_ref()
        .map(|(_, _, written)| *written > MAX_LOG_BYTES)
        .unwrap_or(false);
    let needs_open = oversized
        || slot
            .as_ref()
            .map(|(cached, _, _)| cached != &path)
            .unwrap_or(true);
    if needs_open {
        *slot = None;
        let mut existing = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        if oversized || existing > MAX_LOG_BYTES {
            let _ = std::fs::rename(&path, home.join("app.log.1"));
            existing = 0;
        }
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            Ok(file) => *slot = Some((path.clone(), file, existing)),
            Err(_) => return,
        }
    }
    if let Some((_, file, written)) = slot.as_mut() {
        if file.write_all(line.as_bytes()).is_ok() {
            *written += line.len() as u64;
        }
    }
}

pub(crate) fn timestamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}", now.as_secs())
}

pub(crate) fn default_import_dir() -> String {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return String::new();
    };
    let path = PathBuf::from(appdata).join("Cindy").join("voice-models");
    if path.is_dir() {
        path.display().to_string()
    } else {
        String::new()
    }
}
