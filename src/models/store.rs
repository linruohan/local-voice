use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use super::{asset, local_name, migrate_legacy_home, Asset, Role, ASSETS};

#[derive(Clone)]
pub struct Store {
    home: PathBuf,
    models: PathBuf,
}

impl Store {
    pub fn new(home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        let models = home.join("models");
        let store = Self { home, models };
        store.migrate_layout();
        store
    }

    pub fn with_models_dir(home: impl Into<PathBuf>, models: impl Into<PathBuf>) -> Self {
        let store = Self {
            home: home.into(),
            models: models.into(),
        };
        store.migrate_layout();
        store
    }

    pub fn resolve(explicit: Option<&Path>) -> Result<Self> {
        if let Some(path) = explicit {
            return Ok(Self::new(path));
        }
        if let Some(value) = std::env::var_os("LOCAL_VOICE_HOME") {
            if !value.is_empty() {
                return Ok(Self::new(PathBuf::from(value)));
            }
        }
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("XDG_DATA_HOME"))
            .or_else(|| std::env::var_os("HOME"))
            .context("cannot determine a data directory; pass --home")?;
        let home = PathBuf::from(base).join("local-voice");
        migrate_legacy_home(&home);
        Ok(Self::new(home))
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn models_dir(&self) -> &Path {
        &self.models
    }

    pub fn path(&self, asset: &Asset) -> PathBuf {
        let mut dir = self.models_dir().to_path_buf();
        if !asset.subdir.is_empty() {
            dir = dir.join(asset.subdir);
        }
        if asset.role.keeps_canonical_name() {
            dir.join(asset.file)
        } else {
            dir.join(local_name(asset))
        }
    }

    pub(super) fn marker(&self, asset: &Asset) -> PathBuf {
        let name = if asset.role.keeps_canonical_name() {
            format!("{}.verified", asset.file)
        } else {
            format!("{}.verified", local_name(asset))
        };
        self.path(asset).with_file_name(name)
    }

    pub fn is_installed(&self, asset: &Asset) -> bool {
        self.is_present(asset) && self.marker(asset).is_file()
    }

    /// File is on disk with the expected size, even if it has not been hashed yet.
    pub fn is_present(&self, asset: &Asset) -> bool {
        fs::metadata(self.path(asset))
            .map(|meta| meta.len() == asset.bytes)
            .unwrap_or(false)
    }

    pub fn needs_verify(&self) -> bool {
        ASSETS
            .iter()
            .any(|asset| self.is_present(asset) && !self.marker(asset).is_file())
    }

    pub fn statuses(&self) -> Vec<(&'static Asset, bool)> {
        ASSETS
            .iter()
            .map(|asset| (asset, self.is_installed(asset)))
            .collect()
    }

    pub fn require(&self, role: Role) -> Result<PathBuf> {
        let asset = asset(role);
        if self.is_installed(asset) {
            return Ok(self.path(asset));
        }
        if self.is_present(asset) {
            bail!(
                "model {} is present but not verified; run `local-voice models verify`",
                asset.file
            );
        }
        bail!(
            "model {} is missing; run `local-voice models download` or `local-voice models import <dir>`",
            asset.file
        )
    }

    pub fn all_present(&self) -> bool {
        ASSETS.iter().all(|asset| self.is_installed(asset))
    }
}
