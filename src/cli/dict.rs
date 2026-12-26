use std::path::Path;

use anyhow::{bail, Result};
use local_voice::dictionary::Dictionary;

use super::{load_dictionary, DictCommand};

pub(crate) use super::literal::literal;

pub(super) fn dict(home: &Path, command: DictCommand) -> Result<()> {
    let path = Dictionary::path_in(home);
    let mut dictionary = load_dictionary(home);

    match command {
        DictCommand::List => {
            if dictionary.entries.is_empty() {
                println!("dictionary is empty ({})", path.display());
                return Ok(());
            }
            for entry in &dictionary.entries {
                let variants = if entry.variants.is_empty() {
                    "-".to_string()
                } else {
                    entry.variants.join(", ")
                };
                println!("{:<24} <- {}  ({} hits)", entry.term, variants, entry.hits);
            }
            println!(
                "\n{} terms, {} variants, auto-learn {}",
                dictionary.entries.len(),
                dictionary.variant_count(),
                if dictionary.auto_learn { "on" } else { "off" }
            );
            Ok(())
        }
        DictCommand::Add { term, variants } => {
            if !dictionary.add_term(&term) && dictionary.term(&term).is_none() {
                bail!("cannot add {term}");
            }
            for variant in &variants {
                dictionary.add_variants(&term, variant);
            }
            dictionary.save(&path)?;
            println!("saved {term} -> {}", path.display());
            Ok(())
        }
        DictCommand::Remove { term } => {
            if dictionary.remove(&term) {
                dictionary.save(&path)?;
                println!("removed {term}");
            } else {
                println!("no entry named {term}");
            }
            Ok(())
        }
        other => super::dict_more::dict_more(home, &path, &mut dictionary, other),
    }
}
