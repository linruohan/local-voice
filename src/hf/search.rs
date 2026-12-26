use anyhow::{Context, Result};
use serde::Deserialize;

use super::{encode, endpoint, get, HfFile, HfModel};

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
