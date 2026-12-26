use std::path::Path;

use anyhow::Result;
use local_voice::audio::{read_wav, to_target_rate, TARGET_RATE};
use local_voice::chunker;

pub(crate) fn chunk_report(wav: &Path) -> Result<()> {
    let clip = read_wav(wav)?;
    let samples = to_target_rate(clip);
    let spans = chunker::split(&samples, TARGET_RATE as usize);
    let total = samples.len() as f32 / TARGET_RATE as f32;
    println!("duration {:.2}s, {} chunk(s)", total, spans.len());
    for (index, span) in spans.iter().enumerate() {
        println!(
            "  {:<2} {:>7.2}s -> {:>7.2}s ({:.2}s)",
            index + 1,
            span.start as f32 / TARGET_RATE as f32,
            span.end as f32 / TARGET_RATE as f32,
            span.len() as f32 / TARGET_RATE as f32
        );
    }
    Ok(())
}
