use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use local_voice::abi::{resolve_lib_dir, Sherpa, SpeakerExtractor, Vad};
use local_voice::audio::{read_wav, to_target_rate, TARGET_RATE};
use local_voice::chunker;
use local_voice::gate::{self, thresholds, Voiceprint};
use local_voice::mic;
use local_voice::models::{asset, Role, Store, ASSETS};
use local_voice::pipeline::{default_threads, Engine, EngineOptions};

#[derive(Parser)]
#[command(
    name = "local-voice",
    about = "Offline voice input: SenseVoice ASR, silero VAD and speaker gate on sherpa-onnx"
)]
struct Cli {
    #[arg(long, global = true)]
    home: Option<PathBuf>,

    #[arg(long, global = true)]
    lib_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Doctor {
        #[arg(long)]
        json: bool,
    },
    Models {
        #[command(subcommand)]
        command: ModelsCommand,
    },
    Transcribe {
        wav: PathBuf,
        #[arg(long, default_value = "auto")]
        language: String,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        no_vad: bool,
        #[arg(long)]
        voiceprint: Option<PathBuf>,
        #[arg(long, default_value = "standard")]
        strictness: String,
        #[arg(long)]
        threads: Option<i32>,
    },
    Enroll {
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        threads: Option<i32>,
        files: Vec<PathBuf>,
    },
    Mic {
        #[arg(long)]
        device: Option<String>,
        #[arg(long, default_value = "auto")]
        language: String,
        #[arg(long)]
        voiceprint: Option<PathBuf>,
        #[arg(long, default_value = "standard")]
        strictness: String,
        #[arg(long)]
        threads: Option<i32>,
    },
    Chunk {
        wav: PathBuf,
    },
}

#[derive(Subcommand)]
enum ModelsCommand {
    Status,
    Verify,
    Import {
        dir: PathBuf,
    },
    Download {
        #[arg(long)]
        base_url: Option<String>,
    },
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let store = Store::resolve(cli.home.as_deref())?;

    match cli.command {
        Command::Doctor { json } => doctor(&store, cli.lib_dir.as_deref(), json),
        Command::Models { command } => models(&store, command),
        Command::Transcribe {
            wav,
            language,
            json,
            no_vad,
            voiceprint,
            strictness,
            threads,
        } => transcribe(
            &store,
            cli.lib_dir.as_deref(),
            &wav,
            &language,
            json,
            !no_vad,
            voiceprint.as_deref(),
            &strictness,
            threads.unwrap_or_else(default_threads),
        ),
        Command::Enroll {
            out,
            threads,
            files,
        } => enroll(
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
        } => {
            let strictness = thresholds(&strictness)?;
            let print = match voiceprint.as_deref() {
                Some(path) => Some(Voiceprint::load(path)?),
                None => None,
            };
            let normalized = chunker::normalize_language(&language);
            let engine = Engine::new(EngineOptions {
                lib_dir: cli.lib_dir.as_deref(),
                store: &store,
                language: normalized.as_deref(),
                threads: threads.unwrap_or_else(default_threads),
                need_vad: true,
                need_speaker: print.is_some(),
            })?;
            let _ = strictness;
            mic::run(&engine, device.as_deref())
        }
        Command::Chunk { wav } => chunk_report(&wav),
    }
}

fn doctor(store: &Store, lib_dir: Option<&Path>, json: bool) -> Result<()> {
    let lib = resolve_lib_dir(lib_dir);
    let mut version = None;
    let mut lib_ok = false;
    let mut lib_error = None;

    match &lib {
        Ok(dir) => match Sherpa::load(dir) {
            Ok(sherpa) => {
                lib_ok = true;
                version = Some(sherpa.version());
            }
            Err(error) => lib_error = Some(format!("{error:#}")),
        },
        Err(error) => lib_error = Some(format!("{error:#}")),
    }

    let statuses: Vec<(&'static str, bool, u64)> = store
        .statuses()
        .into_iter()
        .map(|(asset, installed)| (asset.file, installed, asset.bytes))
        .collect();

    if json {
        let payload = serde_json::json!({
            "home": store.home().display().to_string(),
            "models_dir": store.models_dir().display().to_string(),
            "lib_dir": lib.as_ref().map(|dir| dir.display().to_string()).ok(),
            "sherpa_version": version,
            "abi_ok": local_voice::abi::abi_offsets_ok(),
            "threads": default_threads(),
            "models": statuses.iter().map(|(file, installed, bytes)| serde_json::json!({
                "file": file,
                "installed": installed,
                "bytes": bytes,
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(());
    }

    println!("home        {}", store.home().display());
    println!("models      {}", store.models_dir().display());
    match &lib {
        Ok(dir) => println!("libs        {}", dir.display()),
        Err(_) => println!("libs        <not found>"),
    }
    println!(
        "sherpa      {}",
        version.clone().unwrap_or_else(|| "<unavailable>".to_string())
    );
    println!(
        "abi         {}",
        if local_voice::abi::abi_offsets_ok() {
            "ok"
        } else {
            "MISMATCH"
        }
    );
    println!("threads     {}", default_threads());
    println!();
    for asset in ASSETS.iter() {
        let installed = store.is_installed(asset);
        println!(
            "{:<12} {:<40} {:>10} {}",
            asset.role.label(),
            asset.file,
            human_bytes(asset.bytes),
            if installed { "ok" } else { "missing" }
        );
    }
    println!();

    if !lib_ok {
        println!(
            "hint: run scripts/fetch-sherpa.ps1 or pass --lib-dir with sherpa-onnx-c-api.dll + onnxruntime.dll"
        );
        if let Some(error) = lib_error {
            println!("detail: {error}");
        }
    }
    if !store.all_present() {
        println!("hint: run `local-voice models import <dir>` or `local-voice models download --base-url <url>`");
    }

    Ok(())
}

fn models(store: &Store, command: ModelsCommand) -> Result<()> {
    match command {
        ModelsCommand::Status => {
            for (asset, installed) in store.statuses() {
                println!(
                    "{:<12} {:<40} {:>10} {}",
                    asset.role.label(),
                    asset.file,
                    human_bytes(asset.bytes),
                    if installed { "ok" } else { "missing" }
                );
            }
            Ok(())
        }
        ModelsCommand::Verify => {
            let mut failures = 0;
            for (file, ok) in store.verify()? {
                println!("{file:<44} {}", if ok { "ok" } else { "BAD" });
                if !ok {
                    failures += 1;
                }
            }
            if failures > 0 {
                bail!("{failures} model file(s) failed verification");
            }
            Ok(())
        }
        ModelsCommand::Import { dir } => {
            let imported = store.import_dir(&dir)?;
            if imported.is_empty() {
                println!("nothing to import; every asset is already installed or no checksum matched");
            } else {
                for line in imported {
                    println!("imported {line}");
                }
            }
            Ok(())
        }
        ModelsCommand::Download { base_url } => {
            let base = base_url
                .or_else(|| std::env::var("LOCAL_VOICE_CDN").ok())
                .context("pass --base-url or set LOCAL_VOICE_CDN")?;
            let mut current = String::new();
            let downloaded = store.download(&base, |file, done, total| {
                if current != file {
                    current = file.to_string();
                    eprintln!();
                }
                let percent = if total > 0 {
                    done as f64 * 100.0 / total as f64
                } else {
                    0.0
                };
                eprint!(
                    "\r{file:<44} {:>6.1}%  {}/{}",
                    percent,
                    human_bytes(done),
                    human_bytes(total)
                );
            })?;
            eprintln!();
            if downloaded.is_empty() {
                println!("all models already installed");
            } else {
                for file in downloaded {
                    println!("downloaded {file}");
                }
            }
            Ok(())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn transcribe(
    store: &Store,
    lib_dir: Option<&Path>,
    wav: &Path,
    language: &str,
    json: bool,
    use_vad: bool,
    voiceprint: Option<&Path>,
    strictness: &str,
    threads: i32,
) -> Result<()> {
    let limits = thresholds(strictness)?;
    let print = match voiceprint {
        Some(path) => Some(Voiceprint::load(path)?),
        None => None,
    };
    let normalized = chunker::normalize_language(language);

    let clip = read_wav(wav)?;
    let samples = to_target_rate(&clip);

    let mut engine = Engine::new(EngineOptions {
        lib_dir,
        store,
        language: normalized.as_deref(),
        threads,
        need_vad: use_vad,
        need_speaker: print.is_some(),
    })?;

    let report = engine.transcribe(&samples, TARGET_RATE, use_vad, print.as_ref(), limits)?;

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", report.text);
    }

    Ok(())
}

fn enroll(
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
    let sherpa = std::sync::Arc::new(Sherpa::load(&lib)?);
    let vad_model = store.require(Role::Vad)?;
    let speaker_model = store.require(Role::Speaker)?;

    let vad = Vad::new(
        &sherpa,
        &vad_model,
        local_voice::pipeline::VAD_THRESHOLD,
        local_voice::pipeline::VAD_MIN_SILENCE,
        local_voice::pipeline::VAD_MIN_SPEECH,
        local_voice::pipeline::VAD_MAX_SPEECH,
        local_voice::pipeline::VAD_WINDOW_SIZE,
        local_voice::pipeline::VAD_BUFFER_SECONDS,
    )?;
    let extractor = SpeakerExtractor::new(&sherpa, &speaker_model)?;

    let mut clips = Vec::new();
    for file in files {
        let clip = read_wav(file)?;
        let samples = to_target_rate(&clip);
        vad.reset();
        let speech = gate::extract_speech(&vad, &samples);
        let joined: Vec<f32> = speech.into_iter().flatten().collect();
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

fn chunk_report(wav: &Path) -> Result<()> {
    let clip = read_wav(wav)?;
    let samples = to_target_rate(&clip);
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

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[allow(dead_code)]
fn describe_asset(role: Role) -> String {
    asset(role).file.to_string()
}
