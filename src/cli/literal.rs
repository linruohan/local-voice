use std::path::Path;

use anyhow::{bail, Result};

use super::LiteralCommand;

pub(crate) fn literal(home: &Path, command: LiteralCommand) -> Result<()> {
    let path = local_voice::literal::LiteralBook::path_in(home);
    let mut book = local_voice::literal::LiteralBook::load(&path);
    match command {
        LiteralCommand::List => {
            if book.rules.is_empty() {
                println!("no literal replacements ({})", path.display());
                return Ok(());
            }
            for rule in &book.rules {
                println!("{} -> {}", rule.from, rule.to);
            }
            Ok(())
        }
        LiteralCommand::Add { from, to } => {
            if !book.add(&from, &to) {
                bail!("cannot add literal replacement");
            }
            book.save(&path)?;
            println!("saved {from} -> {to}");
            Ok(())
        }
        LiteralCommand::Remove { from } => {
            if book.remove(&from) {
                book.save(&path)?;
                println!("removed {from}");
            } else {
                println!("no replacement named {from}");
            }
            Ok(())
        }
    }
}
