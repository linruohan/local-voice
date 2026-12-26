use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModelSettings {
    pub models_dir: String,
    /// Model ids the user turned off ("sensevoice", "qwen3-0.6b"); dictation
    /// falls back to the other one when the chosen model is off or missing.
    pub disabled_models: Vec<String>,
    /// Model ids queued for deletion while recording; kept on disk so a
    /// restart finishes the delete once no capture is running.
    pub pending_deletes: Vec<String>,
}
