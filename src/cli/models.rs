use anyhow::{bail, Result};
use local_voice::models::{Store, ASSETS};

use super::{human_bytes, ModelsCommand};

pub(crate) fn report_unready_models(store: &Store) {
    for asset in ASSETS.iter() {
        if store.is_installed(asset) {
            continue;
        }
        if store.is_present(asset) {
            println!("still unverified {} ({})", asset.file, asset.role.label());
        } else {
            println!("still missing {} ({})", asset.file, asset.role.label());
        }
    }
}

pub(super) fn models(store: &Store, command: ModelsCommand) -> Result<()> {
    match command {
        ModelsCommand::Status => {
            for (asset, installed) in store.statuses() {
                let label = if installed {
                    "ok"
                } else if store.is_present(asset) {
                    "unverified"
                } else {
                    "missing"
                };
                println!(
                    "{:<12} {:<40} {:>10} {}",
                    asset.role.label(),
                    asset.file,
                    human_bytes(asset.bytes),
                    label
                );
            }
            Ok(())
        }
        ModelsCommand::Verify => {
            let mut failures = 0;
            for (file, ok) in store.verify()? {
                let present = ASSETS
                    .iter()
                    .find(|asset| asset.file == file)
                    .map(|asset| store.path(asset).is_file())
                    .unwrap_or(false);
                let label = if ok {
                    "ok"
                } else if present {
                    "BAD"
                } else {
                    "missing"
                };
                println!("{file:<44} {label}");
                if !ok {
                    failures += 1;
                }
            }
            if failures > 0 {
                bail!("{failures} model file(s) failed verification");
            }
            Ok(())
        }
        ModelsCommand::Import { dir } => {
            let imported = store.import_dir(&dir)?;
            if imported.is_empty() {
                println!(
                    "nothing to import; every asset is already installed or no checksum matched"
                );
            } else {
                for line in imported {
                    println!("imported {line}");
                }
            }
            Ok(())
        }
        ModelsCommand::InstallZip { zip } => {
            let results = store.install_zip(&zip)?;
            for (file, ok) in &results {
                println!("{file:<44} {}", if *ok { "ok" } else { "BAD" });
            }
            println!("installed and verified {} model file(s)", results.len());
            Ok(())
        }
        ModelsCommand::DownloadZip { base_url, model } => {
            let mut current = String::new();
            let results = store.download_zip(
                base_url.as_deref(),
                model.as_deref(),
                |file, done, total| {
                    if current != file {
                        current = file.to_string();
                        eprintln!();
                    }
                    eprint!("\r{}", super::download_progress(file, done, total));
                },
            )?;
            eprintln!();
            for (file, ok) in &results {
                println!("{file:<44} {}", if *ok { "ok" } else { "BAD" });
            }
            println!("installed and verified {} model file(s)", results.len());
            Ok(())
        }
        ModelsCommand::Download {
            base_url,
            source,
            model,
        } => match model {
            Some(entry) => super::models_download::download_catalog(store, &entry),
            None => super::models_download::download_models(store, base_url, source),
        },
        other => super::browse::browse(store, other),
    }
}
