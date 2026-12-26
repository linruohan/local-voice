//! Read a SentencePiece `bpe.model` and write the `piece\tscore` vocab sherpa-onnx expects.

use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};

pub fn write_vocab(model: &Path, vocab: &Path) -> Result<()> {
    let bytes = fs::read(model).with_context(|| format!("cannot read {}", model.display()))?;
    let pieces = parse::parse_pieces(&bytes)?;
    if pieces.is_empty() {
        bail!("{} contains no BPE pieces", model.display());
    }
    let mut out = String::new();
    for (piece, score) in pieces {
        out.push_str(&piece);
        out.push('\t');
        out.push_str(&score.to_string());
        out.push('\n');
    }
    if let Some(parent) = vocab.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(vocab, out).with_context(|| format!("cannot write {}", vocab.display()))?;
    Ok(())
}

mod parse;

#[cfg(test)]
mod tests;
