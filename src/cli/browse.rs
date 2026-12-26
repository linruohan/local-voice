use anyhow::Result;
use local_voice::hf;
use local_voice::models::Store;

use super::{download_progress, human_bytes, ModelsCommand};

pub(super) fn browse(store: &Store, command: ModelsCommand) -> Result<()> {
    match command {
        ModelsCommand::Search { query, limit } => {
            let results = hf::search(&query, limit)?;
            if results.is_empty() {
                println!("no HuggingFace model matched {query}");
                return Ok(());
            }
            println!("{:<58} {:>10} {:>7}  task", "repo", "downloads", "likes");
            for model in results {
                println!(
                    "{:<58} {:>10} {:>7}  {}",
                    model.id, model.downloads, model.likes, model.pipeline_tag
                );
            }
            println!("\nfiles of a repo: local-voice models files <repo>");
            Ok(())
        }
        ModelsCommand::Files { repo } => {
            hf::check_repo(&repo)?;
            let files = hf::files(&repo)?;
            if files.is_empty() {
                println!("{repo} lists no files");
                return Ok(());
            }
            for file in files {
                println!("{:>12}  {}", human_bytes(file.size), file.path);
            }
            Ok(())
        }
        ModelsCommand::Pull { repo, file, sha256 } => {
            let mut current = String::new();
            let path = store.pull(&repo, &file, sha256.as_deref(), |name, done, total| {
                if current != name {
                    current = name.to_string();
                    eprintln!();
                }
                eprint!("\r{}", download_progress(name, done, total));
            })?;
            eprintln!();
            println!("{}", path.display());
            println!("sha256 {}", local_voice::models::sha256_file(&path)?);
            Ok(())
        }
        _ => unreachable!(),
    }
}
