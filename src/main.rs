use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, RwLock};

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use local_voice::abi::{resolve_lib_dir, Sherpa, SpeakerExtractor, Vad};
use local_voice::audio::{read_wav, to_target_rate, TARGET_RATE};
use local_voice::chunker;
use local_voice::config::{settings_path, Settings};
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
    Literal {
        #[command(subcommand)]
        command: LiteralCommand,
    },
    Transcribe {
        wav: PathBuf,
        #[arg(long)]
        language: Option<String>,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        no_vad: bool,
        #[arg(long)]
        no_dict: bool,
        #[arg(long)]
        voiceprint: Option<PathBuf>,
        #[arg(long)]
        strictness: Option<String>,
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
        #[arg(long)]
        language: Option<String>,
        #[arg(long)]
        voiceprint: Option<PathBuf>,
        #[arg(long)]
        strictness: Option<String>,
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
    Eval {
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long)]
        json: bool,
        /// Decode one WAV with no hotwords, target hotwords, and distractors.
        /// Prints counts only.
        #[arg(long)]
        hotwords: Option<PathBuf>,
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
    Export {
        path: String,
    },
    Import {
        path: String,
        /// Replace the current dictionary instead of merging.
        #[arg(long)]
        replace: bool,
    },
    Alias {
        term: String,
        alias: String,
    },
    Forget {
        wrong: String,
    },
}

#[derive(Subcommand)]
enum LiteralCommand {
    List,
    Add { from: String, to: String },
    Remove { from: String },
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
        Command::Literal { command } => literal(&home, command),
        Command::Transcribe {
            wav,
            language,
            json,
            no_vad,
            no_dict,
            voiceprint,
            strictness,
            threads,
        } => {
            let settings = load_settings(&home);
            let language = language.unwrap_or_else(|| settings.language.clone());
            let strictness = strictness.unwrap_or_else(|| settings.strictness.clone());
            // File transcription stays opt-in for the speaker gate: a WAV on
            // disk is often not the enrolled speaker. Live mic mode still
            // follows the saved voiceprint setting.
            let use_vad = if no_vad { false } else { settings.use_vad };
            transcribe(
                &store,
                cli.lib_dir.as_deref(),
                &wav,
                &language,
                json,
                use_vad,
                no_dict,
                voiceprint.as_deref(),
                &strictness,
                threads.unwrap_or(settings.threads.max(1)),
            )
        }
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
        } => {
            let settings = load_settings(&home);
            let language = language.unwrap_or_else(|| settings.language.clone());
            let strictness = strictness.unwrap_or_else(|| settings.strictness.clone());
            let voiceprint = voiceprint.or_else(|| settings.voiceprint());
            if settings.use_voiceprint && voiceprint.is_none() {
                bail!("voiceprint gate is on, but no voiceprint file is configured");
            }
            let device = device.or_else(|| settings.device_name());
            mic_mode(
                &store,
                cli.lib_dir.as_deref(),
                device,
                &language,
                voiceprint,
                &strictness,
                threads.unwrap_or(settings.threads.max(1)),
                hold_key,
                &trigger,
                settings.use_vad,
                settings.live_preview,
                settings.idle_unload_seconds,
            )
        }
        Command::Chunk { wav } => chunk_report(&wav),
        Command::Eval {
            file,
            json,
            hotwords,
        } => {
            if let Some(wav) = hotwords {
                eval_hotwords(&home, cli.lib_dir.as_deref(), &wav, json)
            } else {
                eval_polish(&home, file.as_deref(), json)
            }
        }
    }
}

fn doctor(store: &Store, lib_dir: Option<&Path>, json: bool) -> Result<()> {
    let lib = resolve_lib_dir(lib_dir);
    let mut version = None;
    let mut lib_ok = false;
    let mut lib_error = None;

    match &lib {
        Ok(dir) => match Sherpa::shared(dir) {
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

    let dictionary = load_dictionary(store.home());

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
            "ready_for_dictation": store.ready_for_dictation(false, true),
            "speaker_installed": store.is_installed(asset(Role::Speaker)),
            "models": statuses.iter().map(|(file, installed, bytes)| {
                let present = ASSETS.iter().find(|asset| asset.file == *file).map(|asset| store.is_present(asset)).unwrap_or(false);
                serde_json::json!({
                    "file": file,
                    "installed": installed,
                    "present": present,
                    "bytes": bytes,
                })
            }).collect::<Vec<_>>(),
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
    store.prune_install_cache();
    println!("threads     {}", default_threads());
    println!(
        "dictionary  {} terms, {} variants",
        dictionary.entries.len(),
        dictionary.variant_count()
    );
    println!();
    for asset in ASSETS.iter() {
        let label = if store.is_installed(asset) {
            "ok"
        } else if store.is_present(asset) {
            "unverified"
        } else {
            "missing"
        };
        println!(
            "{:<12} {:<40} {:>10} {}",
            asset.role.label(),
            asset.file,
            human_bytes(asset.bytes),
            label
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
    if store.needs_verify() {
        println!(
            "hint: model files are present but not checksummed; run `local-voice models verify`"
        );
    }
    if store.missing_for_dictation(false, true) > 0 {
        println!("hint: `local-voice models download --source hf`, `models import <dir>` or `models pull <repo> <file>`");
    } else if !store.is_installed(asset(Role::Speaker)) {
        println!("note: speaker model is missing; dictation works with the voiceprint gate off, enrollment still needs `models import` or `models pull`");
    }
    if !store.ready_for_streaming() && store.ready_for_dictation(false, false) {
        println!("note: X-ASR streaming models are missing; switch settings to offline or run `models download`");
    } else if store.ready_for_streaming() && !store.ready_for_hotwords() {
        println!("note: X-ASR bpe.model is missing; streaming still works, hotwords stay off until `models download`");
    }

    Ok(())
}

fn report_unready_models(store: &Store) {
    for asset in ASSETS.iter() {
        if store.is_installed(asset) {
            continue;
        }
        if store.is_present(asset) {
            println!("still unverified {} ({})", asset.file, asset.role.label());
        } else {
            println!("still missing {} ({})", asset.file, asset.role.label());
        }
    }
}

fn models(store: &Store, command: ModelsCommand) -> Result<()> {
    match command {
        ModelsCommand::Status => {
            for (asset, installed) in store.statuses() {
                let label = if installed {
                    "ok"
                } else if store.is_present(asset) {
                    "unverified"
                } else {
                    "missing"
                };
                println!(
                    "{:<12} {:<40} {:>10} {}",
                    asset.role.label(),
                    asset.file,
                    human_bytes(asset.bytes),
                    label
                );
            }
            Ok(())
        }
        ModelsCommand::Verify => {
            let mut failures = 0;
            for (file, ok) in store.verify()? {
                let present = ASSETS
                    .iter()
                    .find(|asset| asset.file == file)
                    .map(|asset| store.path(asset).is_file())
                    .unwrap_or(false);
                let label = if ok {
                    "ok"
                } else if present {
                    "BAD"
                } else {
                    "missing"
                };
                println!("{file:<44} {label}");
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
                        eprint!("\r{}", download_progress(file, done, total));
                    })?;
                    eprintln!();
                    if downloaded.is_empty() {
                        println!("no HuggingFace models needed downloading");
                    } else {
                        for file in downloaded {
                            println!("downloaded {file} from HuggingFace");
                        }
                    }
                    report_unready_models(store);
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
                        eprint!("\r{}", download_progress(file, done, total));
                    })?;
                    eprintln!();
                    if downloaded.is_empty() {
                        println!("all models already installed");
                    } else {
                        for file in downloaded {
                            println!("downloaded {file}");
                        }
                    }
                    report_unready_models(store);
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
            println!("{:<58} {:>10} {:>7}  task", "repo", "downloads", "likes");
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
                eprint!("\r{}", download_progress(name, done, total));
            })?;
            eprintln!();
            println!("{}", path.display());
            println!("sha256 {}", local_voice::models::sha256_file(&path)?);
            Ok(())
        }
    }
}

fn load_settings(home: &Path) -> Settings {
    let (settings, problem) = Settings::load_reporting(&settings_path(home));
    if let Some(problem) = problem {
        eprintln!("warning: {problem}");
    }
    settings
}

fn load_dictionary(home: &Path) -> Dictionary {
    let (dictionary, problem) = Dictionary::load_reporting(&Dictionary::path_in(home));
    if let Some(problem) = problem {
        eprintln!("warning: {problem}");
    }
    dictionary
}

fn literal(home: &Path, command: LiteralCommand) -> Result<()> {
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

fn dict(home: &Path, command: DictCommand) -> Result<()> {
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
        load_dictionary(store.home())
    };

    let clip = read_wav(wav)?;
    let samples = to_target_rate(clip);

    let mut engine = Engine::new(EngineOptions {
        lib_dir,
        store,
        language: normalized.as_deref(),
        threads,
        need_vad: use_vad,
        need_speaker: print.is_some(),
        need_asr: true,
    })?;

    let mut report = engine.transcribe(&samples, TARGET_RATE, use_vad, print.as_ref(), limits)?;
    let settings = load_settings(store.home());
    let polish = local_voice::rewrite::PolishOptions::load(store.home(), &settings);
    for segment in report.segments.iter_mut() {
        segment.text = local_voice::rewrite::polish(&segment.text, &dictionary, &polish);
    }
    report.text = local_voice::rewrite::polish(&report.text, &dictionary, &polish);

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
    use_vad: bool,
    live_preview: bool,
    idle_unload_seconds: u32,
) -> Result<()> {
    let limits = thresholds(strictness)?;
    let normalized = chunker::normalize_language(language);
    if let Some(path) = &voiceprint {
        if !path.is_file() {
            bail!("voiceprint file missing: {}", path.display());
        }
    }

    let mut config = SessionConfig::new(store.home().to_path_buf());
    config.lib_dir = lib_dir.map(|path| path.to_path_buf());
    config.device = device;
    config.language = normalized;
    config.threads = threads;
    config.voiceprint = voiceprint;
    config.strictness = limits;
    config.dictionary = Arc::new(RwLock::new(load_dictionary(store.home())));
    config.use_vad = use_vad;
    config.live_preview = live_preview;
    config.models_dir = store.models_dir().to_path_buf();
    let settings = load_settings(store.home());
    config.apply_settings(&settings);
    if settings.long_dictation {
        config.auto_stop_silence_ms = 0;
    } else if trigger.trim().eq_ignore_ascii_case("toggle") {
        config.auto_stop_silence_ms = settings.toggle_silence_ms;
    } else {
        config.auto_stop_silence_ms = 0;
    }

    let spec = match &hold_key {
        Some(value) => Some(KeySpec::parse(value)?),
        None => None,
    };

    let last_activity = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(now_millis()));
    let activity = std::sync::Arc::clone(&last_activity);
    let engine_ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ready_flag = std::sync::Arc::clone(&engine_ready);
    let session = std::sync::Arc::new(Session::start(config, spec.is_none(), move |event| {
        activity.store(now_millis(), std::sync::atomic::Ordering::Relaxed);
        match event {
            Event::Ready => {
                ready_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                eprintln!("ready");
            }
            Event::Status(message) => {
                if message == "模型已卸载" {
                    ready_flag.store(false, std::sync::atomic::Ordering::Relaxed);
                }
                eprintln!("{message}");
            }
            Event::Partial(text) => eprint!("\r{text:<80}"),
            Event::Final(text) => {
                eprint!("\r{:<80}\r", "");
                println!("{text}");
            }
            Event::Error(message) => eprintln!("error: {message}"),
            Event::Stopped => eprintln!("[stopped]"),
            Event::Version(_) => {}
        }
    }));

    let toggling = match trigger.trim().to_ascii_lowercase().as_str() {
        "toggle" => true,
        "hold" | "" => settings.long_dictation,
        other => bail!("unknown trigger mode {other}; use hold or toggle"),
    } || settings.long_dictation;

    let mut listener = None;
    match spec {
        Some(spec) => {
            let label = spec.label().to_string();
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
                HoldEvent::RedoDown
                | HoldEvent::RedoUp
                | HoldEvent::Correct
                | HoldEvent::SnippetDown
                | HoldEvent::SnippetUp
                | HoldEvent::RememberWord
                | HoldEvent::TempWord
                | HoldEvent::ForgetWord
                | HoldEvent::CorrectLast => {}
            })?);
            if toggling {
                println!("press {label} to start, press again to stop, Ctrl+C to quit");
            } else {
                println!("hold {label} to talk, release to stop, Ctrl+C to quit");
            }
        }
        None => println!("listening, Ctrl+C to quit"),
    }
    let _keep_alive = &listener;

    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        if idle_unload_seconds == 0
            || session.is_recording()
            || !engine_ready.load(std::sync::atomic::Ordering::Relaxed)
        {
            continue;
        }
        let idle_ms =
            now_millis().saturating_sub(last_activity.load(std::sync::atomic::Ordering::Relaxed));
        if idle_ms >= u64::from(idle_unload_seconds) * 1_000 {
            session.unload();
            last_activity.store(now_millis(), std::sync::atomic::Ordering::Relaxed);
        }
    }
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}

fn eval_hotwords(home: &Path, lib_dir: Option<&Path>, wav: &Path, json: bool) -> Result<()> {
    let settings = load_settings(home);
    let dictionary = load_dictionary(home);
    let store = Store::resolve(Some(home))?;
    if !store.ready_for_streaming() {
        bail!("热词回放需要已安装的 X-ASR 流式模型");
    }
    let lib = resolve_lib_dir(lib_dir)?;
    let sherpa = Sherpa::shared(&lib)?;
    let vocab = store.ensure_bpe_vocab()?;
    let recognizer = local_voice::abi::OnlineRecognizer::with_hotwords(
        &sherpa,
        &store.require(Role::StreamEncoder)?,
        &store.require(Role::StreamDecoder)?,
        &store.require(Role::StreamJoiner)?,
        &store.require(Role::StreamTokens)?,
        settings.threads.max(1),
        vocab.as_deref(),
        settings.hotword_score(),
    )?;
    let clip = read_wav(wav)?;
    let samples = to_target_rate(clip);
    let mut targets = dictionary.hotword_terms();
    targets.retain(|term| term.chars().count() > 1);
    targets.truncate(8);
    if targets.is_empty() {
        targets.push("今天天气不错".to_string());
    }
    let mut distractors = Vec::new();
    for entry in &dictionary.entries {
        if !targets.iter().any(|term| term == &entry.term) {
            continue;
        }
        for variant in &entry.variants {
            if variant.chars().count() > 1 && !distractors.iter().any(|known| known == variant) {
                distractors.push(variant.clone());
            }
        }
    }
    if distractors.is_empty() {
        distractors.push("干扰热词".to_string());
    }
    let none = decode_stream(&recognizer, &samples, &[])?;
    let reference = decode_stream(&recognizer, &samples, &targets)?;
    let distractor = decode_stream(&recognizer, &samples, &distractors)?;
    let report =
        local_voice::eval::hotword_report(&none, &reference, &distractor, &targets, &distractors);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for arm in &report.arms {
            println!(
                "{} 目标命中 {} 干扰命中 {} 相对无热词有变化 {}",
                arm.name,
                arm.target_hits,
                arm.distractor_hits,
                if arm.changed { "是" } else { "否" }
            );
        }
    }
    Ok(())
}

fn decode_stream(
    recognizer: &local_voice::abi::OnlineRecognizer,
    samples: &[f32],
    hotwords: &[String],
) -> Result<String> {
    let stream = recognizer.create_stream_with_hotwords(hotwords)?;
    for chunk in samples.chunks(3_200) {
        stream.accept(chunk, TARGET_RATE as i32);
        stream.decode_ready();
    }
    let tail = vec![0.0f32; 8_000];
    stream.accept(&tail, TARGET_RATE as i32);
    stream.finish();
    Ok(stream.text().trim().to_string())
}

fn eval_polish(home: &Path, file: Option<&Path>, json: bool) -> Result<()> {
    let settings = load_settings(home);
    let dictionary = load_dictionary(home);
    let mut cases = if let Some(path) = file {
        if path.extension().and_then(|ext| ext.to_str()) == Some("jsonl") {
            local_voice::eval::load_eval_cases(path)
                .with_context(|| format!("无法读取对照文件 {}", path.display()))?
        } else {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("无法读取对照文件 {}", path.display()))?;
            serde_json::from_str(&text).context("对照文件需要是原文/期望句数组")?
        }
    } else {
        local_voice::eval::builtin_cases()
    };
    if file.is_none() {
        cases.extend(local_voice::eval::retain_live_eval_cases(
            local_voice::eval::load_eval_cases(&local_voice::eval::eval_cases_path(home))
                .context("无法读取 eval_cases.jsonl")?,
            &dictionary,
        ));
    }
    let options = if file.is_some() {
        local_voice::rewrite::PolishOptions::load(home, &settings)
    } else {
        let mut options = local_voice::rewrite::PolishOptions::default();
        options.literals = local_voice::literal::LiteralBook::load(
            &local_voice::literal::LiteralBook::path_in(home),
        )
        .pairs();
        options
    };
    let report = local_voice::eval::run(&cases, &dictionary, &options);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "{} 句，通过 {}，失败 {}；负例 {}，误改 {}",
            report.total, report.passed, report.failed, report.negatives, report.false_rewrites
        );
        for case in &report.cases {
            if !case.ok {
                println!("  {} => {}（期望 {}）", case.raw, case.got, case.expected);
            }
        }
    }
    if report.failed > 0 {
        bail!("定稿对照有 {} 句不一致", report.failed);
    }
    Ok(())
}

fn chunk_report(wav: &Path) -> Result<()> {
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

fn download_progress(name: &str, done: u64, total: u64) -> String {
    if total > 0 {
        let percent = done as f64 * 100.0 / total as f64;
        format!(
            "{name:<44} {percent:>6.1}%  {}/{}",
            human_bytes(done),
            human_bytes(total)
        )
    } else {
        format!("{name:<44}         {}", human_bytes(done))
    }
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
