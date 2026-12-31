mod assets;
mod catalog;
mod files;
pub(in crate::models) use catalog::UNUSED_HF_REPOS;
pub use catalog::{asset, local_name, Asset, Role, ASSETS};
pub use catalog::{
    QWEN3_HF_REPO, XASR_ARCHIVE_BYTES, XASR_ARCHIVE_FILE, XASR_ARCHIVE_SHA256, XASR_DIR_NAME,
};
mod selection;
pub(in crate::models) use files::{
    collect_files, extract_tar_bz2, migrate_legacy_home, same_file, xasr_archive_urls,
};
pub use selection::{catalog_bytes, catalog_model, entry_assets, AsrModel, CatalogModel, CATALOG};

mod store;
pub use store::Store;

mod archive;
mod download;
mod fetch;
mod hash;
mod install;
mod layout;
mod prune;
mod pull;
mod ready;
mod remove;
mod sha256;
mod state;
mod state_checkpoint;
mod stream;
#[cfg(test)]
mod tests;
mod verify;

pub use hash::sha256_file;
