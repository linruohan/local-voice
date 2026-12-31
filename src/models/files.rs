use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use super::catalog::XASR_ARCHIVE_FILE;

pub(in crate::models) fn migrate_legacy_home(home: &std::path::Path) {
    if home.exists() {
        return;
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let legacy = PathBuf::from(local).join("local-voice");
    if !legacy.is_dir() || legacy == home {
        return;
    }
    if fs::rename(&legacy, home).is_ok() {
        return;
    }
    let _ = copy_dir(&legacy, home);
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

pub(in crate::models) fn xasr_archive_urls() -> Vec<String> {
    vec![
        crate::hf::resolve_url("lujihong/sherpa-onnx-asr", XASR_ARCHIVE_FILE),
        crate::hf::resolve_url("onemira/zipformer-zh-en-480ms-onnx", XASR_ARCHIVE_FILE),
        format!(
            "https://hk.gh-proxy.org/https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/{XASR_ARCHIVE_FILE}"
        ),
    ]
}

pub(in crate::models) fn extract_tar_bz2(archive: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    let status = std::process::Command::new("tar")
        .arg("-xjf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .status()
        .context("cannot run tar to extract the X-ASR archive")?;
    if !status.success() {
        bail!("tar failed to extract {}", archive.display());
    }
    Ok(())
}

pub(in crate::models) fn same_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

pub(in crate::models) fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}
