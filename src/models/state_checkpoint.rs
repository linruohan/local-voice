use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::state::Sha256State;

const HASHER_MAGIC: &[u8; 8] = b"LVSHA256";
const HASHER_VERSION: u32 = 1;
const HASHER_RECORD_LEN: usize = 8 + 4 + 8 + 32 + 1 + 64;

impl Sha256State {
    pub(super) fn sidecar(part: &Path) -> PathBuf {
        let mut name = part.as_os_str().to_os_string();
        name.push(".sha");
        PathBuf::from(name)
    }

    pub(super) fn save(&self, path: &Path) -> Result<()> {
        let mut record = [0u8; HASHER_RECORD_LEN];
        record[..8].copy_from_slice(HASHER_MAGIC);
        record[8..12].copy_from_slice(&HASHER_VERSION.to_le_bytes());
        record[12..20].copy_from_slice(&self.bytes.to_le_bytes());
        for (index, word) in self.state.iter().enumerate() {
            let start = 20 + index * 4;
            record[start..start + 4].copy_from_slice(&word.to_le_bytes());
        }
        record[52] = self.filled as u8;
        record[53..].copy_from_slice(&self.block);
        let tmp = {
            let mut name = path.as_os_str().to_os_string();
            name.push(".tmp");
            PathBuf::from(name)
        };
        fs::write(&tmp, record).with_context(|| format!("cannot write {}", tmp.display()))?;
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path)
            .with_context(|| format!("cannot move {} into place", tmp.display()))?;
        Ok(())
    }

    pub(super) fn load(path: &Path, expected_bytes: u64) -> Option<Self> {
        let record = fs::read(path).ok()?;
        if record.len() != HASHER_RECORD_LEN || &record[..8] != HASHER_MAGIC {
            return None;
        }
        let version = u32::from_le_bytes(record[8..12].try_into().ok()?);
        let bytes = u64::from_le_bytes(record[12..20].try_into().ok()?);
        if version != HASHER_VERSION || bytes != expected_bytes {
            return None;
        }
        let mut state = [0u32; 8];
        for (index, word) in state.iter_mut().enumerate() {
            let start = 20 + index * 4;
            *word = u32::from_le_bytes(record[start..start + 4].try_into().ok()?);
        }
        let filled = record[52] as usize;
        if filled >= 64 || (bytes as usize % 64) != filled {
            return None;
        }
        let mut block = [0u8; 64];
        block.copy_from_slice(&record[53..]);
        Some(Self {
            state,
            block,
            filled,
            bytes,
        })
    }
}
