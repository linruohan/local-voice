use anyhow::{Context, Result};
use local_voice::models::Store;

use super::download_progress;
use super::models::report_unready_models;

pub(super) fn download_catalog(store: &Store, model: &str) -> Result<()> {
    let mut current = String::new();
    let downloaded = store.download_model(model, |file, done, total| {
        if current != file {
            current = file.to_string();
            eprintln!();
        }
        eprint!("\r{}", download_progress(file, done, total));
    })?;
    eprintln!();
    if downloaded.is_empty() {
        println!("{model}: nothing to download (already installed)");
    } else {
        for file in downloaded {
            println!("downloaded {file}");
        }
    }
    Ok(())
}

pub(super) fn download_models(
    store: &Store,
    base_url: Option<String>,
    source: String,
) -> Result<()> {
    match source.trim().to_ascii_lowercase().as_str() {
        "hf" | "huggingface" => {
            let mut current = String::new();
            let downloaded = store.download_hf(|file, done, total| {
                if current != file {
                    current = file.to_string();
                    eprintln!();
                }
                eprint!("\r{}", download_progress(file, done, total));
            })?;
            eprintln!();
            if downloaded.is_empty() {
                println!("no HuggingFace models needed downloading");
            } else {
                for file in downloaded {
                    println!("downloaded {file} from HuggingFace");
                }
            }
            report_unready_models(store);
            Ok(())
        }
        _ => {
            let base = base_url
                .or_else(|| std::env::var("LOCAL_VOICE_CDN").ok())
                .context("pass --base-url or set LOCAL_VOICE_CDN")?;
            let mut current = String::new();
            let downloaded = store.download(&base, |file, done, total| {
                if current != file {
                    current = file.to_string();
                    eprintln!();
                }
                eprint!("\r{}", download_progress(file, done, total));
            })?;
            eprintln!();
            if downloaded.is_empty() {
                println!("all models already installed");
            } else {
                for file in downloaded {
                    println!("downloaded {file}");
                }
            }
            report_unready_models(store);
            Ok(())
        }
    }
}
