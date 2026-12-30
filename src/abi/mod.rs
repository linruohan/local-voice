use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::ptr;

use anyhow::{bail, Context, Result};

pub const SAMPLE_RATE: i32 = 16_000;
pub const FEATURE_DIM: i32 = 80;

mod layout;
pub use layout::SpeechSegment;
use layout::*;

mod libdir;
pub use libdir::{dll_names, resolve_lib_dir};

mod runtime;
mod symbols;
pub use runtime::Sherpa;

mod offline;
mod online;
mod speaker;
#[cfg(test)]
mod tests;
mod vad;

pub use offline::Recognizer;
pub use online::{join_hotwords, OnlineModel, OnlineRecognizer, OnlineStream, Transcription};
pub use speaker::SpeakerExtractor;
pub use vad::{Segment, Vad, VadParams};

pub(super) fn cstring_path(path: &Path) -> Result<CString> {
    CString::new(path.to_string_lossy().as_bytes())
        .with_context(|| format!("path contains a NUL byte: {}", path.display()))
}

pub(super) unsafe fn read_c_string_at(base: *const c_void, offset: usize) -> String {
    let slot = (base as *const u8).add(offset) as *const *const c_char;
    let value = ptr::read_unaligned(slot);
    if value.is_null() {
        String::new()
    } else {
        CStr::from_ptr(value).to_string_lossy().into_owned()
    }
}

pub(super) fn prefer_dll_dir(dir: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW;
        let wide: Vec<u16> = dir
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let ok = unsafe { SetDllDirectoryW(wide.as_ptr()) };
        if ok == 0 {
            bail!("failed to prefer DLL directory {}", dir.display());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        Ok(())
    }
}

pub(in crate::abi) fn normalize_tag(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let stripped = trimmed
        .trim_start_matches("<|")
        .trim_end_matches("|>")
        .trim();
    let cleaned = stripped.replace("<|", "").replace("|>", "");
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

pub use layout::{abi_layout_report, abi_offsets_ok};
