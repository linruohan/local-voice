use std::path::{Path, PathBuf};

use anyhow::{bail, Result};

pub fn dll_names() -> [&'static str; 2] {
    ["sherpa-onnx-c-api.dll", "onnxruntime.dll"]
}

pub fn resolve_lib_dir(explicit: Option<&Path>) -> Result<PathBuf> {
    let mut tried: Vec<PathBuf> = Vec::new();

    if let Some(dir) = explicit {
        if dir.join("sherpa-onnx-c-api.dll").is_file() {
            return Ok(dir.to_path_buf());
        }
        tried.push(dir.to_path_buf());
    }

    if let Ok(env) = std::env::var("SHERPA_ONNX_LIB_DIR") {
        let dir = PathBuf::from(env);
        if dir.join("sherpa-onnx-c-api.dll").is_file() {
            return Ok(dir);
        }
        tried.push(dir);
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for candidate in [
                dir.join("libs"),
                dir.join("..").join("libs"),
                dir.join("..").join("..").join("libs"),
                dir.to_path_buf(),
            ] {
                if candidate.join("sherpa-onnx-c-api.dll").is_file() {
                    return Ok(candidate);
                }
                tried.push(candidate);
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let dir = cwd.join("libs");
        if dir.join("sherpa-onnx-c-api.dll").is_file() {
            return Ok(dir);
        }
        tried.push(dir);
    }

    let rendered = tried
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");

    bail!(
        "sherpa-onnx-c-api.dll not found; pass --lib-dir, set SHERPA_ONNX_LIB_DIR, or place the DLLs in ./libs. Tried: {rendered}"
    )
}
