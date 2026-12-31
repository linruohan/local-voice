use std::path::Path;

use anyhow::{bail, Result};
use cpal::traits::{DeviceTrait, HostTrait};

use crate::abi::{Sherpa, SpeakerExtractor, Vad};
use crate::audio::TARGET_RATE;
use crate::gate::{self, Voiceprint};
use crate::models::{Role, Store};
use crate::pipeline::VAD_PARAMS;

pub const MAX_CLIP_SECONDS: f32 = 30.0;

#[cfg(windows)]
fn audio_devices_present() -> bool {
    #[link(name = "winmm")]
    extern "system" {
        fn waveOutGetNumDevs() -> u32;
    }
    // WASAPI enumeration can access-violate on headless Windows runners and
    // machines with no audio endpoints; skip it when there is no device.
    unsafe { waveOutGetNumDevs() > 0 }
}

#[cfg(not(windows))]
fn audio_devices_present() -> bool {
    true
}

pub fn input_devices() -> Vec<String> {
    if !audio_devices_present() {
        return Vec::new();
    }
    let _host_guard = crate::capture::lock_audio_host();
    let host = cpal::default_host();
    let mut names = Vec::new();
    if let Ok(devices) = host.input_devices() {
        for device in devices {
            if let Ok(name) = device.name() {
                if !name.trim().is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    names
}

mod capture;
mod record;
pub use record::Recorder;

pub struct Enrolled {
    pub voiceprint: Voiceprint,
    pub speech_seconds: Vec<f32>,
}

pub fn build_voiceprint(
    store: &Store,
    lib_dir: Option<&Path>,
    clips: &[Vec<f32>],
) -> Result<Enrolled> {
    let lib = crate::abi::resolve_lib_dir(lib_dir)?;
    let sherpa = Sherpa::shared(&lib)?;
    let vad_model = store.require(Role::Vad)?;
    let speaker_model = store.require(Role::Speaker)?;

    let vad = Vad::new(&sherpa, &vad_model, VAD_PARAMS)?;
    let extractor = SpeakerExtractor::new(&sherpa, &speaker_model)?;

    let mut speech_clips = Vec::new();
    let mut speech_seconds = Vec::new();

    for (index, clip) in clips.iter().enumerate() {
        if clip.is_empty() {
            bail!("第 {} 段是空的", index + 1);
        }
        vad.reset();
        let joined = gate::join_speech(gate::extract_speech(&vad, clip));
        let seconds = joined.len() as f32 / TARGET_RATE as f32;
        if seconds <= 0.0 {
            bail!("第 {} 段没有检测到语音", index + 1);
        }
        speech_seconds.push(seconds);
        speech_clips.push(joined);
    }

    let voiceprint = gate::build_enrollment(&extractor, &speech_clips, TARGET_RATE)?;
    Ok(Enrolled {
        voiceprint,
        speech_seconds,
    })
}

#[cfg(test)]
mod tests;
