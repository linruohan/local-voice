use anyhow::{bail, Context, Result};

pub(in crate::models) fn content_range_total(header: &str) -> Option<u64> {
    let total = header.rsplit('/').next()?.trim();
    if total.is_empty() || total == "*" {
        return None;
    }
    total.parse().ok().filter(|value| *value > 0)
}

pub(super) fn header_u64(response: &ureq::Response, name: &str) -> Option<u64> {
    response
        .header(name)
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
}

pub(super) fn response_total(
    response: &ureq::Response,
    existing: u64,
    resume: bool,
    expected: u64,
    linked: u64,
) -> u64 {
    if let Some(total) = response
        .header("content-range")
        .and_then(content_range_total)
    {
        return total;
    }
    if let Some(size) = header_u64(response, "x-linked-size") {
        return size;
    }
    if linked > 0 {
        return linked;
    }
    let body = header_u64(response, "content-length").unwrap_or(0);
    if resume && body > 0 {
        existing + body
    } else if body > 0 {
        body
    } else {
        expected
    }
}

pub(in crate::models) fn resolve_redirect(base: &str, location: &str) -> Result<String> {
    let location = location.trim();
    if location.is_empty() {
        bail!("redirect from {base} is missing Location");
    }
    if location.starts_with("https://") || location.starts_with("http://") {
        return Ok(location.to_string());
    }
    let scheme_end = base
        .find("://")
        .with_context(|| format!("download URL is missing a scheme: {base}"))?;
    let rest = &base[scheme_end + 3..];
    let host_end = rest.find('/').unwrap_or(rest.len());
    let origin = &base[..scheme_end + 3 + host_end];
    if location.starts_with('/') {
        Ok(format!("{origin}{location}"))
    } else {
        let prefix = base
            .rsplit_once('/')
            .map(|(head, _)| head)
            .unwrap_or(origin);
        Ok(format!("{prefix}/{location}"))
    }
}

pub(super) fn fetch_response(url: &str, range_from: u64) -> Result<(ureq::Response, u64)> {
    let agent = crate::hf::agent_no_redirect();
    let mut current = url.to_string();
    let mut linked = 0u64;
    for _ in 0..8 {
        let mut request = agent.get(&current).set("User-Agent", "local-voice");
        if range_from > 0 {
            request = request.set("Range", &format!("bytes={range_from}-"));
        }
        let response = match request.call() {
            Ok(response) => response,
            Err(ureq::Error::Status(code, response)) if (300..400).contains(&code) => response,
            Err(error) => return Err(error).with_context(|| format!("request failed: {current}")),
        };
        if let Some(size) = header_u64(&response, "x-linked-size") {
            linked = size;
        }
        let status = response.status();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = response
                .header("location")
                .with_context(|| format!("redirect from {current} is missing Location"))?;
            current = resolve_redirect(&current, location)?;
            continue;
        }
        if status == 416 {
            bail!(ureq::Error::Status(416, response));
        }
        if !(200..300).contains(&status) {
            bail!(ureq::Error::Status(status, response));
        }
        return Ok((response, linked));
    }
    bail!("too many redirects while downloading {url}")
}
