use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use local_voice::abi::{resolve_lib_dir, Sherpa, SpeakerExtractor, Vad};
use local_voice::audio::{read_wav, to_target_rate, TARGET_RATE};
use local_voice::chunker;
use local_voice::dictionary::Dictionary;
use local_voice::gate::{self, thresholds, Voiceprint};
use local_voice::hf;
use local_voice::hotkey::{HoldEvent, HoldListener, KeySpec};
use local_voice::mic::{Event, Session, SessionConfig};
use local_voice::models::{asset, Role, Store, ASSETS};
use local_voice::pipeline::{default_threads, Engine, EngineOptions};

#[derive(Parser)]
#[command(
    name = "local-voice",
    about = "Offline voice input: SenseVoice ASR, silero VAD, speaker gate, personal dictionary"
)]
struct Cli {
    #[arg(long, global = true)]
    home: Option<PathBuf>,

    #[arg(long, global = true)]
    lib_dir: Option<PathBuf>,

    #[arg(long, global = true)]
    models_dir: Option<PathBuf>,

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
    Dict {
        #[command(subcommand)]
        command: DictCommand,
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
        no_dict: bool,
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
        #[arg(long)]
        hold_key: Option<String>,
        #[arg(long, default_value = "hold", value_name = "hold|toggle")]
        trigger: String,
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
        #[arg(long, default_value = "cdn", value_name = "cdn|hf")]
        source: String,
    },
    Search {
        query: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    Files {
        repo: String,
    },
    Pull {
        repo: String,
        file: String,
        #[arg(long)]
        sha256: Option<String>,
    },
}

#[derive(Subcommand)]
enum DictCommand {
    List,
    Add {
        term: String,
        #[arg(long = "variant")]
        variants: Vec<String>,
    },
    Remove {
        term: String,
    },
    Learn {
        heard: String,
        corrected: String,
    },
    Correct {
        text: String,
    },
    Clear,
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
    let resolved = Store::resolve(cli.home.as_deref())?;
    let home = resolved.home().to_path_buf();
    let store = match cli.models_dir.as_deref() {
        Some(dir) => Store::with_models_dir(home.clone(), dir),
        None => resolved,
    };

    match cli.command {
        Command::Doctor { json } => doctor(&store, cli.lib_dir.as_deref(), json),
        Command::Models { command } => models(&store, command),
        Command::Dict { command } => dict(&home, command),
        Command::Transcribe {
            wav,
            language,
            json,
            no_vad,
            no_dict,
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
            no_dict,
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
            hold_key,
            trigger,
        } => mic_mode(
            &store,
            cli.lib_dir.as_deref(),
            device,
            &language,
            voiceprint,
            &strictness,
            threads.unwrap_or_else(default_threads),
            hold_key,
            &trigger,
        ),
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

    let dictionary = Dictionary::load(&Dictionary::path_in(store.home()));

    if json {
        let payload = serde_json::json!({
            "home": store.home().display().to_string(),
            "models_dir": store.models_dir().display().to_string(),
            "lib_dir": lib.as_ref().map(|dir| dir.display().to_string()).ok(),
            "sherpa_version": version,
            "abi_ok": local_voice::abi::abi_offsets_ok(),
            "threads": default_threads(),
            "dictionary_terms": dictionary.entries.len(),
            "dictionary_variants": dictionary.variant_count(),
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
        version
            .clone()
            .unwrap_or_else(|| "<unavailable>".to_string())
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
    println!(
        "dictionary  {} terms, {} variants",
        dictionary.entries.len(),
        dictionary.variant_count()
    );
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
        println!("hint: `local-voice models download --source hf`, `models import <dir>` or `models pull <repo> <file>`");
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
                println!(
                    "nothing to import; every asset is already installed or no checksum matched"
                );
            } else {
                for line in imported {
                    println!("imported {line}");
                }
            }
            Ok(())
        }
        ModelsCommand::Download { base_url, source } => {
            match source.trim().to_ascii_lowercase().as_str() {
                "hf" | "huggingface" => {
                    let mut current = String::new();
                    let downloaded = store.download_hf(|file, done, total| {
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
                            println!("downloaded {file} from HuggingFace");
                        }
                    }
                    Ok(())
                }
                _ => {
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
        ModelsCommand::Search { query, limit } => {
            let results = hf::search(&query, limit)?;
            if results.is_empty() {
                println!("no HuggingFace model matched {query}");
                return Ok(());
            }
            println!(
                "{:<58} {:>10} {:>7}  task",
                "repo", "downloads", "likes"
            );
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
                let percent = if total > 0 {
                    done as f64 * 100.0 / total as f64
                } else {
                    0.0
                };
                eprint!(
                    "\r{name:<44} {:>6.1}%  {}/{}",
                    percent,
                    human_bytes(done),
                    human_bytes(total)
                );
            })?;
            eprintln!();
            println!("{}", path.display());
            println!("sha256 {}", local_voice::models::sha256_file(&path)?);
            Ok(())
        }
    }
}

fn dict(home: &Path, command: DictCommand) -> Result<()> {
    let path = Dictionary::path_in(home);
    let mut dictionary = Dictionary::load(&path);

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
                dictionary.add_variant(&term, variant);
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
        DictCommand::Learn { heard, corrected } => {
            let changes = dictionary.learn(&heard, &corrected);
            if changes.is_empty() {
                println!("nothing to learn from these two strings");
                return Ok(());
            }
            dictionary.save(&path)?;
            for change in changes {
                println!("learned {} -> {}", change.from, change.to);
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
    no_dict: bool,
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
    let dictionary = if no_dict {
        Dictionary::default()
    } else {
        Dictionary::load(&Dictionary::path_in(store.home()))
    };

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

    let mut report = engine.transcribe(&samples, TARGET_RATE, use_vad, print.as_ref(), limits)?;
    if dictionary.enabled {
        for segment in report.segments.iter_mut() {
            segment.text = dictionary.correct(&segment.text);
        }
        report.text = dictionary.correct(&report.text);
    }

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

#[allow(clippy::too_many_arguments)]
fn mic_mode(
    store: &Store,
    lib_dir: Option<&Path>,
    device: Option<String>,
    language: &str,
    voiceprint: Option<PathBuf>,
    strictness: &str,
    threads: i32,
    hold_key: Option<String>,
    trigger: &str,
) -> Result<()> {
    let limits = thresholds(strictness)?;
    let normalized = chunker::normalize_language(language);

    let mut config = SessionConfig::new(store.home().to_path_buf());
    config.lib_dir = lib_dir.map(|path| path.to_path_buf());
    config.device = device;
    config.language = normalized;
    config.threads = threads;
    config.voiceprint = voiceprint;
    config.strictness = limits;
    config.dictionary = Dictionary::load(&Dictionary::path_in(store.home()));

    let spec = match &hold_key {
        Some(value) => Some(KeySpec::parse(value)?),
        None => None,
    };

    let session = std::sync::Arc::new(Session::start(
        config,
        spec.is_none(),
        |event| match event {
            Event::Ready => eprintln!("ready"),
            Event::Status(message) => eprintln!("{message}"),
            Event::Partial(text) => eprint!("\r{text:<80}"),
            Event::Final(text) => {
                eprint!("\r{:<80}\r", "");
                println!("{text}");
            }
            Event::Error(message) => eprintln!("error: {message}"),
            Event::Stopped => eprintln!("[stopped]"),
        },
    ));

    let toggling = match trigger.trim().to_ascii_lowercase().as_str() {
        "toggle" => true,
        "hold" | "" => false,
        other => bail!("unknown trigger mode {other}; use hold or toggle"),
    };

    let mut listener = None;
    match spec {
        Some(spec) => {
            let pressed = std::sync::Arc::clone(&session);
            listener = Some(HoldListener::start(spec, move |event| match event {
                HoldEvent::Down => {
                    if toggling {
                        if pressed.is_recording() {
                            pressed.release();
                        } else {
                            pressed.press();
                        }
                    } else {
                        pressed.press();
                    }
                }
                HoldEvent::Up => {
                    if !toggling {
                        pressed.release();
                    }
                }
            })?);
            if toggling {
                println!(
                    "press {} to start, press again to stop, Ctrl+C to quit",
                    spec.label()
                );
            } else {
                println!(
                    "hold {} to talk, release to stop, Ctrl+C to quit",
                    spec.label()
                );
            }
        }
        None => println!("listening, Ctrl+C to quit"),
    }
    let _keep_alive = &listener;

    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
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
