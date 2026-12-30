use anyhow::{bail, Result};
use clap::Parser;
use local_voice::models::Store;
use local_voice::pipeline::default_threads;

use super::{dict, doctor, eval, load_settings, models, speech, Cli, Command};

pub(super) fn run() -> Result<()> {
    let cli = Cli::parse();
    let resolved = Store::resolve(cli.home.as_deref())?;
    let home = resolved.home().to_path_buf();
    let store = match cli.models_dir.as_deref() {
        Some(dir) => Store::with_models_dir(home.clone(), dir),
        None => resolved,
    };

    match cli.command {
        Command::Doctor { json } => doctor::doctor(&store, cli.lib_dir.as_deref(), json),
        Command::Models { command } => models::models(&store, command),
        Command::Dict { command } => dict::dict(&home, command),
        Command::Literal { command } => dict::literal(&home, command),
        Command::Transcribe {
            wav,
            language,
            asr_model,
            json,
            no_vad,
            no_dict,
            voiceprint,
            strictness,
            threads,
        } => {
            let settings = load_settings(&home);
            let language = language.unwrap_or_else(|| settings.language_hint().unwrap_or_default());
            let strictness = strictness.unwrap_or_else(|| settings.engine.strictness.clone());
            // File transcription stays opt-in for the speaker gate: a WAV on
            // disk is often not the enrolled speaker. Live mic mode still
            // follows the saved voiceprint setting.
            let use_vad = if no_vad {
                false
            } else {
                settings.engine.use_vad
            };
            let asr_model = asr_model.unwrap_or_else(|| settings.engine.asr_model.clone());
            speech::transcribe(speech::TranscribeArgs {
                store: &store,
                lib_dir: cli.lib_dir.as_deref(),
                wav: &wav,
                language: &language,
                asr_model: &asr_model,
                json,
                use_vad,
                no_dict,
                voiceprint: voiceprint.as_deref(),
                strictness: &strictness,
                threads: threads.unwrap_or(settings.engine.threads.max(1)),
            })
        }
        Command::Enroll {
            out,
            threads,
            files,
        } => speech::enroll(
            &store,
            cli.lib_dir.as_deref(),
            &files,
            &out,
            threads.unwrap_or_else(default_threads),
        ),
        Command::Mic {
            device,
            language,
            voiceprint,
            strictness,
            threads,
            hold_key,
            trigger,
        } => {
            let settings = load_settings(&home);
            let language = language.unwrap_or_else(|| settings.language_hint().unwrap_or_default());
            let strictness = strictness.unwrap_or_else(|| settings.engine.strictness.clone());
            let voiceprint = voiceprint.or_else(|| settings.voiceprint());
            if settings.engine.use_voiceprint && voiceprint.is_none() {
                bail!("voiceprint gate is on, but no voiceprint file is configured");
            }
            let device = device.or_else(|| settings.device_name());
            speech::mic_mode(speech::MicArgs {
                store: &store,
                lib_dir: cli.lib_dir.as_deref(),
                device,
                language: &language,
                voiceprint,
                strictness: &strictness,
                threads: threads.unwrap_or(settings.engine.threads.max(1)),
                hold_key,
                trigger: &trigger,
                use_vad: settings.engine.use_vad,
                live_preview: settings.engine.live_preview,
                idle_unload_seconds: settings.engine.idle_unload_seconds,
            })
        }
        Command::Chunk { wav } => eval::chunk_report(&wav),
        Command::Eval {
            file,
            json,
            hotwords,
        } => {
            if let Some(wav) = hotwords {
                eval::eval_hotwords(&home, cli.lib_dir.as_deref(), &wav, json)
            } else {
                eval::eval_polish(&home, file.as_deref(), json)
            }
        }
    }
}
