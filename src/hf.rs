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
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(60));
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

fn get(url: &str) -> Result<String> {
    let response = agent()
        .get(url)
        .set("User-Agent", "local-voice")
        .call()
        .with_context(|| format!("request failed: {url}"))?;
    response
        .into_string()
        .with_context(|| format!("cannot read the response from {url}"))
}

fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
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
}
