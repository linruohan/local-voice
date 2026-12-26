use std::fs;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result};

use super::super::hash::Sha256State;
use super::remove_hasher_sidecar;

pub(super) fn resume_hasher<F>(
    target: &Path,
    sidecar: &Path,
    existing: u64,
    resume: bool,
    total: u64,
    progress: &mut F,
    mut buffer: &mut [u8],
) -> Result<(Sha256State, u64, u64)>
where
    F: FnMut(u64, u64),
{
    let mut hasher = Sha256State::new();
    let mut done = 0u64;
    let mut last_report = 0u64;
    if resume {
        if let Some(saved) = Sha256State::load(&sidecar, existing) {
            hasher = saved;
            done = existing;
        } else {
            let mut prior = fs::File::open(target)
                .with_context(|| format!("cannot reopen {}", target.display()))?;
            loop {
                let read = prior.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
                done += read as u64;
                if done - last_report >= 1 << 20 {
                    progress(done, total);
                    last_report = done;
                }
            }
            let _ = hasher.save(&sidecar);
        }
    } else {
        remove_hasher_sidecar(target);
    }

    Ok((hasher, done, last_report))
}
