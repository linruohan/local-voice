use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct Dictionary {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub auto_learn: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub pending: Vec<Pending>,
    /// First Han→English name sights. A second same-app sight becomes an alias.
    #[serde(default)]
    pub name_evidence: Vec<NameEvidence>,
    /// Bumped on every content mutation so the compiled index can detect
    /// staleness without walking all entries.
    #[serde(skip, default)]
    data_version: u64,
    /// Lazily built correction index shared across recognition calls.
    #[serde(skip, default)]
    compiled: RwLock<Option<Arc<index::CompiledCorrections>>>,
    /// Cached hotword list, rebuilt when the dictionary or the calendar day changes.
    #[serde(skip, default)]
    hotwords: RwLock<Option<(u64, u64, Arc<Vec<String>>)>>,
}

impl Clone for Dictionary {
    fn clone(&self) -> Self {
        Self {
            version: self.version,
            entries: self.entries.clone(),
            auto_learn: self.auto_learn,
            enabled: self.enabled,
            pending: self.pending.clone(),
            name_evidence: self.name_evidence.clone(),
            data_version: self.data_version,
            // The compiled snapshot is immutable; each copy keeps its own lock
            // and rebuilds after a later mutation bumps data_version.
            compiled: RwLock::new(
                self.compiled
                    .read()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone(),
            ),
            hotwords: RwLock::new(
                self.hotwords
                    .read()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone(),
            ),
        }
    }
}

fn default_version() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

impl Default for Dictionary {
    fn default() -> Self {
        Self {
            version: 1,
            entries: Vec::new(),
            auto_learn: false,
            enabled: true,
            pending: Vec::new(),
            name_evidence: Vec::new(),
            data_version: 0,
            compiled: RwLock::new(None),
            hotwords: RwLock::new(None),
        }
    }
}

mod compile;
mod types;
pub use types::{Change, Entry, LearnOutcome, NameEvidence, Pending};

mod alias;
mod api;
mod api_variant;
mod boundary;
mod helpers;
mod hotwords;
pub(in crate::dictionary) use helpers::*;
mod correct;
mod diff;
mod expand;
mod index;
mod learn;
mod learn_undo;
mod merge;
mod names;
mod pending;
mod pending_stale;
mod persist;
mod query;
mod rules;
mod rules_name;
mod suggest;
mod suggest_tail;
mod words;

#[cfg(test)]
mod tests;
