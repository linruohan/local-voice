use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use anyhow::Result;

use super::hash::Sha256State;

pub(super) fn remove_hasher_sidecar(part: &Path) {
    let sidecar = Sha256State::sidecar(part);
    let _ = fs::remove_file(&sidecar);
    let mut tmp = sidecar.as_os_str().to_os_string();
    tmp.push(".tmp");
    let _ = fs::remove_file(PathBuf::from(tmp));
}

pub(super) fn remove_download_part(part: &Path) {
    let _ = fs::remove_file(part);
    remove_hasher_sidecar(part);
}

mod retry;
use retry::{is_retryable, retry_delay, DOWNLOAD_ATTEMPTS};
#[cfg(test)]
pub(in crate::models) use retry::{retryable_io, retryable_status};

pub(super) fn fetch_to_file<F>(
    url: &str,
    target: &Path,
    expected: u64,
    mut progress: F,
) -> Result<String>
where
    F: FnMut(u64, u64),
{
    let mut last_error = None;
    for attempt in 1..=DOWNLOAD_ATTEMPTS {
        match fetch_once(url, target, expected, &mut progress) {
            Ok(digest) => return Ok(digest),
            Err(error) if attempt < DOWNLOAD_ATTEMPTS && is_retryable(&error) => {
                thread::sleep(retry_delay(attempt, &error));
                last_error = Some(error);
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("download failed: {url}")))
}

mod http;
#[cfg(test)]
pub(in crate::models) use http::{content_range_total, resolve_redirect};

mod body;
mod body_resume;
use body::fetch_once;
