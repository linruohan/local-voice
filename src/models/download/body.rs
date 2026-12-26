use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::Path;

use anyhow::{Context, Result};

use super::super::hash::Sha256State;
use super::http::{fetch_response, response_total};
use super::remove_download_part;

pub(super) fn fetch_once<F>(
    url: &str,
    target: &Path,
    expected: u64,
    progress: &mut F,
) -> Result<String>
where
    F: FnMut(u64, u64),
{
    let mut existing = fs::metadata(target).map(|meta| meta.len()).unwrap_or(0);
    if expected > 0 && existing > expected {
        remove_download_part(target);
        existing = 0;
    }

    let (response, linked) = match fetch_response(url, existing) {
        Ok(pair) => pair,
        Err(error)
            if existing > 0
                && error.chain().any(|cause| {
                    matches!(
                        cause.downcast_ref::<ureq::Error>(),
                        Some(ureq::Error::Status(416, _))
                    )
                }) =>
        {
            remove_download_part(target);
            return fetch_once(url, target, expected, progress);
        }
        Err(error) => return Err(error),
    };

    let resume = existing > 0 && response.status() == 206;
    if existing > 0 && !resume {
        existing = 0;
    }

    let total = response_total(&response, existing, resume, expected, linked);
    let sidecar = Sha256State::sidecar(target);
    let mut buffer = vec![0u8; 1 << 20];
    let (mut hasher, mut done, mut last_report) = super::body_resume::resume_hasher(
        target,
        &sidecar,
        existing,
        resume,
        total,
        progress,
        &mut buffer,
    )?;
    let file = if resume {
        OpenOptions::new()
            .append(true)
            .open(target)
            .with_context(|| format!("cannot append {}", target.display()))?
    } else {
        fs::File::create(target).with_context(|| format!("cannot create {}", target.display()))?
    };
    let mut writer = BufWriter::new(file);
    let mut reader = response.into_reader();

    if done > 0 {
        progress(done, total);
        last_report = done;
    }

    loop {
        let read = match reader.read(&mut buffer) {
            Ok(read) => read,
            Err(error) => {
                let _ = writer.flush();
                let _ = hasher.save(&sidecar);
                return Err(error).with_context(|| format!("cannot read {url}"));
            }
        };
        if read == 0 {
            break;
        }
        if let Err(error) = writer.write_all(&buffer[..read]) {
            let _ = writer.flush();
            let _ = hasher.save(&sidecar);
            return Err(error).with_context(|| format!("cannot write {}", target.display()));
        }
        hasher.update(&buffer[..read]);
        done += read as u64;
        if done - last_report >= 1 << 20 {
            let _ = writer.flush();
            let _ = hasher.save(&sidecar);
            progress(done, total);
            last_report = done;
        }
    }

    writer.flush()?;
    progress(done, if total > 0 { total } else { done });

    Ok(hex::encode(hasher.finalize()))
}
