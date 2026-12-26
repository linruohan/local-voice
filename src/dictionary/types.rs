use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub term: String,
    #[serde(default)]
    pub variants: Vec<String>,
    /// Spellings that bias the decoder and correction suggestions, but are
    /// not rewritten automatically.
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub hits: u64,
    /// Unix seconds of the latest dictation that used this term. 0 means unused.
    #[serde(default)]
    pub last_used: u64,
    /// Times the user undid or ignored an automatic rewrite of this term.
    #[serde(default)]
    pub ignored: u32,
    /// True when the term was created by silent learning rather than by hand.
    #[serde(default)]
    pub auto: bool,
    /// Unix seconds when an automatic variant last became live. 0 means unknown.
    #[serde(default)]
    pub confirmed_at: u64,
}

/// A correction seen once. It becomes a live variant after a second independent edit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Pending {
    pub from: String,
    pub to: String,
    #[serde(default = "default_seen")]
    pub seen: u32,
    /// Unix seconds of the latest sighting. 0 means an older file with no stamp.
    #[serde(default)]
    pub seen_at: u64,
}

fn default_seen() -> u32 {
    1
}

/// One Han spelling rewritten as an English proper name in a given app.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NameEvidence {
    pub from: String,
    pub to: String,
    pub app: String,
    #[serde(default)]
    pub seen_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub from: String,
    pub to: String,
}

/// What a learn pass did: which changes were newly recorded and which the
/// dictionary already knew.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LearnOutcome {
    pub applied: Vec<Change>,
    pub known: Vec<Change>,
    pub pending: Vec<Change>,
    pub undone: Vec<Change>,
}
