use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::Deserialize;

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

#[derive(Deserialize)]
struct ModelSummary {
    id: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    likes: u64,
    #[serde(default)]
    pipeline_tag: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct RepoInfo {
    #[serde(default)]
    siblings: Vec<Sibling>,
}

#[derive(Deserialize)]
struct Sibling {
    rfilename: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    lfs: Option<Lfs>,
}

#[derive(Deserialize)]
struct Lfs {
    #[serde(default)]
    size: Option<u64>,
}

pub fn endpoint() -> String {
    std::env::var("HF_ENDPOINT")
        .unwrap_or_else(|_| "https://huggingface.co".to_string())
        .trim_end_matches('/')
        .to_string()
}

pub fn search(query: &str, limit: usize) -> Result<Vec<HfModel>> {
    let url = format!(
        "{}/api/models?search={}&limit={}&full=true",
        endpoint(),
        encode(query),
        limit.max(1)
    );
    let body = get(&url)?;
    let raw: Vec<ModelSummary> =
        serde_json::from_str(&body).with_context(|| format!("unexpected response from {url}"))?;
    Ok(raw
        .into_iter()
        .map(|model| HfModel {
            id: model.id,
            downloads: model.downloads,
            likes: model.likes,
            pipeline_tag: model.pipeline_tag.unwrap_or_default(),
            tags: model.tags,
        })
        .collect())
}

pub fn files(repo: &str) -> Result<Vec<HfFile>> {
    let url = format!("{}/api/models/{}?blobs=true", endpoint(), repo);
    let body = get(&url)?;
    let info: RepoInfo =
        serde_json::from_str(&body).with_context(|| format!("unexpected response from {url}"))?;
    Ok(info
        .siblings
        .into_iter()
        .map(|sibling| HfFile {
            path: sibling.rfilename,
            size: sibling
                .lfs
                .and_then(|lfs| lfs.size)
                .or(sibling.size)
                .unwrap_or(0),
        })
        .collect())
}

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

pub fn agent() -> ureq::Agent {
    agent_with_redirects(5)
}

pub(crate) fn agent_no_redirect() -> ureq::Agent {
    agent_with_redirects(0)
}

fn agent_with_redirects(redirects: u32) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(60))
        .redirects(redirects);
    if let Some(proxy) = proxy_from_env() {
        if let Ok(proxy) = ureq::Proxy::new(&proxy) {
            builder = builder.proxy(proxy);
        }
    }
    if let Some(config) = system_tls() {
        builder = builder.tls_config(config);
    }
    builder.build()
}

#[allow(deprecated)]
fn system_tls() -> Option<std::sync::Arc<rustls::ClientConfig>> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut roots = rustls::RootCertStore::empty();
    let mut loaded = 0usize;
    for certificate in rustls_native_certs::load_native_certs().certs {
        if roots.add(certificate).is_ok() {
            loaded += 1;
        }
    }
    if loaded == 0 {
        return None;
    }
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Some(std::sync::Arc::new(config))
}

fn proxy_from_env() -> Option<String> {
    for name in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(value) = std::env::var(name) {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

pub(crate) fn retryable_status(code: u16) -> bool {
    matches!(code, 408 | 425 | 429 | 500 | 502 | 503 | 504)
}

pub(crate) fn retry_after_seconds(error: &ureq::Error) -> Option<u64> {
    match error {
        ureq::Error::Status(_, response) => response
            .header("Retry-After")
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|seconds| *seconds > 0),
        ureq::Error::Transport(_) => None,
    }
}

pub(crate) fn retry_delay(attempt: u32, status: Option<u16>, retry_after: Option<u64>) -> Duration {
    if let Some(seconds) = retry_after {
        return Duration::from_secs(seconds.clamp(1, 60));
    }
    let base = if status == Some(429) { 2 } else { 1 };
    Duration::from_secs((base << (attempt.saturating_sub(1))).min(30))
}

fn get(url: &str) -> Result<String> {
    let mut last_error = None;
    for attempt in 1..=4 {
        match agent().get(url).set("User-Agent", "local-voice").call() {
            Ok(response) => {
                return response
                    .into_string()
                    .with_context(|| format!("cannot read the response from {url}"));
            }
            Err(error) => {
                let retry = match &error {
                    ureq::Error::Status(code, _) => retryable_status(*code),
                    ureq::Error::Transport(_) => true,
                };
                let status = match &error {
                    ureq::Error::Status(code, _) => Some(*code),
                    ureq::Error::Transport(_) => None,
                };
                let wait = retry_delay(attempt, status, retry_after_seconds(&error));
                let wrapped = anyhow::Error::new(error).context(format!("request failed: {url}"));
                if attempt < 4 && retry {
                    std::thread::sleep(wait);
                    last_error = Some(wrapped);
                    continue;
                }
                return Err(wrapped);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("request failed: {url}")))
}

fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_spaces_and_keeps_slashes_when_asked() {
        assert_eq!(encode("a b"), "a%20b");
        assert!(resolve_url("owner/repo", "sub dir/file.onnx").ends_with("sub%20dir/file.onnx"));
    }

    #[test]
    fn waits_longer_when_rate_limited() {
        assert_eq!(retry_delay(1, Some(429), None), Duration::from_secs(2));
        assert_eq!(retry_delay(2, Some(503), None), Duration::from_secs(2));
        assert_eq!(retry_delay(1, Some(429), Some(7)), Duration::from_secs(7));
        assert!(retryable_status(429));
    }
}
