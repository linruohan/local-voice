use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "local-voice",
    about = "Offline voice input: SenseVoice ASR, silero VAD, speaker gate, personal dictionary"
)]
pub(crate) struct Cli {
    #[arg(long, global = true)]
    pub(crate) home: Option<PathBuf>,

    #[arg(long, global = true)]
    pub(crate) lib_dir: Option<PathBuf>,

    #[arg(long, global = true)]
    pub(crate) models_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Subcommand)]
pub(crate) enum Command {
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
        /// Final ASR model: sensevoice (default) or qwen3-0.6b
        #[arg(long)]
        asr_model: Option<String>,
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

pub(crate) use super::commands::{DictCommand, LiteralCommand, ModelsCommand};
