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
    resolve_at(&endpoint(), repo, file)
}

fn resolve_at(base: &str, repo: &str, file: &str) -> String {
    format!(
        "{}/{}/resolve/main/{}",
        base.trim_end_matches('/'),
        repo,
        file.split('/').map(encode).collect::<Vec<_>>().join("/")
    )
}

/// Primary URL plus mirrors to try in order when the Hub is unreachable
/// (Voxt walks its proxy then mirrors the same way). HF_ENDPOINT names a
/// mirror; https://hf-mirror.com is always added last unless it is primary.
pub fn resolve_urls(repo: &str, file: &str) -> Vec<String> {
    let primary = endpoint();
    let mut urls = vec![resolve_at(&primary, repo, file)];
    let mirror = "https://hf-mirror.com";
    if primary != mirror {
        urls.push(resolve_at(mirror, repo, file));
    }
    urls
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
