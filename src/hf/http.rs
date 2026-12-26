use std::time::Duration;

use anyhow::{Context, Result};

use super::retry::{retry_after_seconds, retry_delay, retryable_status};

pub fn agent() -> ureq::Agent {
    agent_with_redirects(5)
}

pub(crate) fn agent_no_redirect() -> ureq::Agent {
    agent_with_redirects(0)
}

pub(super) fn agent_with_redirects(redirects: u32) -> ureq::Agent {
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
pub(super) fn system_tls() -> Option<std::sync::Arc<rustls::ClientConfig>> {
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

pub(super) fn proxy_from_env() -> Option<String> {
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

pub(super) fn get(url: &str) -> Result<String> {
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

pub(super) fn encode(value: &str) -> String {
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
