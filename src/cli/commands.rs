use std::path::PathBuf;

use clap::Subcommand;

#[derive(Subcommand)]
pub(crate) enum ModelsCommand {
    Status,
    Verify,
    Import {
        dir: PathBuf,
    },
    /// Extract a model zip, place files into their model folders and verify.
    InstallZip {
        zip: PathBuf,
    },
    /// Download prebuilt model zip archive(s), extract, place and verify.
    DownloadZip {
        #[arg(long)]
        base_url: Option<String>,
        /// One zip only: sensevoice, qwen3-0.6b, x-asr, silero-vad or speaker
        #[arg(long)]
        model: Option<String>,
    },
    Download {
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long, default_value = "cdn", value_name = "cdn|hf")]
        source: String,
        /// Download one catalogue entry only: sensevoice, qwen3-0.6b, x-asr or vad
        #[arg(long)]
        model: Option<String>,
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
pub(crate) enum DictCommand {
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
pub(crate) enum LiteralCommand {
    List,
    Add { from: String, to: String },
    Remove { from: String },
}
