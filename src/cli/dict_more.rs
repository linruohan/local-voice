use std::path::Path;

use anyhow::Result;
use local_voice::dictionary::Dictionary;

use super::DictCommand;

pub(super) fn dict_more(
    _home: &Path,
    path: &Path,
    dictionary: &mut Dictionary,
    command: DictCommand,
) -> Result<()> {
    match command {
        DictCommand::Learn { heard, corrected } => {
            let outcome = dictionary.learn_outcome(&heard, &corrected);
            if outcome.applied.is_empty()
                && outcome.pending.is_empty()
                && outcome.known.is_empty()
                && outcome.undone.is_empty()
            {
                println!("nothing to learn from these two strings");
                return Ok(());
            }
            dictionary.save(&path)?;
            for change in &outcome.pending {
                println!(
                    "candidate {} -> {} (repeat once to confirm)",
                    change.from, change.to
                );
            }
            for change in &outcome.applied {
                println!("learned {} -> {}", change.from, change.to);
            }
            for change in &outcome.known {
                println!("already knew {} -> {}", change.from, change.to);
            }
            for change in &outcome.undone {
                println!("undid {} -> {}", change.from, change.to);
            }
            Ok(())
        }
        DictCommand::Correct { text } => {
            let (corrected, replacements) = dictionary.correct_counted(&text);
            println!("{corrected}");
            eprintln!("{replacements} replacement(s)");
            Ok(())
        }
        DictCommand::Clear => {
            dictionary.clear();
            dictionary.save(&path)?;
            println!("dictionary cleared");
            Ok(())
        }
        DictCommand::Export { path: dest } => {
            dictionary.save(Path::new(&dest))?;
            println!("exported {}", dest);
            Ok(())
        }
        DictCommand::Import { path: src, replace } => {
            let incoming = Dictionary::load(Path::new(&src));
            let added = if replace {
                dictionary.replace_from(&incoming)
            } else {
                dictionary.merge_from(&incoming)
            };
            dictionary.save(&path)?;
            if replace {
                println!("replaced dictionary with {added} term(s) from {src}");
            } else {
                println!("imported {added} item(s) from {src}");
            }
            Ok(())
        }
        DictCommand::Alias { term, alias } => {
            if dictionary.add_alias(&term, &alias) {
                dictionary.save(&path)?;
                println!("alias {alias} -> {term}");
            } else {
                println!("alias not added");
            }
            Ok(())
        }
        DictCommand::Forget { wrong } => {
            if dictionary.forget_variant(&wrong) {
                dictionary.save(&path)?;
                println!("forgot {wrong}");
            } else {
                println!("no rule for {wrong}");
            }
            Ok(())
        }
        DictCommand::List | DictCommand::Add { .. } | DictCommand::Remove { .. } => {
            unreachable!("list, add and remove stay in dict.rs")
        }
    }
}
