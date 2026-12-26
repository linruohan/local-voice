use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use local_voice::abi::{resolve_lib_dir, Sherpa, SpeakerExtractor, Vad};
use local_voice::audio::{read_wav, to_target_rate, TARGET_RATE};
use local_voice::gate;
use local_voice::models::{Role, Store};

pub(crate) fn enroll(
    store: &Store,
    lib_dir: Option<&Path>,
    files: &[PathBuf],
    out: &Path,
    _threads: i32,
) -> Result<()> {
    if files.len() < gate::ENROLLMENT_CLIP_COUNT {
        bail!(
            "enrollment needs {} WAV clips, got {}",
            gate::ENROLLMENT_CLIP_COUNT,
            files.len()
        );
    }

    let lib = resolve_lib_dir(lib_dir)?;
    let sherpa = Sherpa::shared(&lib)?;
    let vad_model = store.require(Role::Vad)?;
    let speaker_model = store.require(Role::Speaker)?;

    let vad = Vad::new(&sherpa, &vad_model, local_voice::pipeline::VAD_PARAMS)?;
    let extractor = SpeakerExtractor::new(&sherpa, &speaker_model)?;

    let mut clips = Vec::new();
    for file in files {
        let clip = read_wav(file)?;
        let samples = to_target_rate(clip);
        vad.reset();
        let joined = gate::join_speech(gate::extract_speech(&vad, &samples));
        if joined.is_empty() {
            bail!("{} contains no detectable speech", file.display());
        }
        clips.push(joined);
    }

    let voiceprint = gate::build_enrollment(&extractor, &clips, TARGET_RATE)?;
    voiceprint.save(out)?;

    println!(
        "voiceprint written to {} (dim {}, clips {})",
        out.display(),
        voiceprint.dim,
        voiceprint.clips
    );
    Ok(())
}
