use anyhow::{bail, Result};

#[derive(Debug, Clone)]
pub struct HfModel {
    pub id: String,
    pub downloads: u64,
    pub likes: u64,
    pub pipeline_tag: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct HfFile {
    pub path: String,
    pub size: u64,
}

pub fn endpoint() -> String {
    std::env::var("HF_ENDPOINT")
        .unwrap_or_else(|_| "https://huggingface.co".to_string())
        .trim_end_matches('/')
        .to_string()
}

pub use search::{files, search};

pub fn resolve_url(repo: &str, file: &str) -> String {
    format!(
        "{}/{}/resolve/main/{}",
        endpoint(),
        repo,
        file.split('/').map(encode).collect::<Vec<_>>().join("/")
    )
}

pub fn check_repo(repo: &str) -> Result<()> {
    if repo.trim().is_empty() || repo.contains("//") {
        bail!("not a HuggingFace repo id such as k2-fsa/sherpa-onnx-sense-voice");
    }
    Ok(())
}

mod http;
mod retry;
mod search;
pub use http::agent;
pub(crate) use http::agent_no_redirect;
use http::{encode, get};
pub(crate) use retry::{retry_after_seconds, retry_delay, retryable_status};

#[cfg(test)]
mod tests;
