use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LearnSettings {
    /// Ctrl+Alt+F5/F6/F7 act on the selected short word.
    pub word_shortcuts: bool,
    /// Ctrl+Alt+F8 corrects the last native sentence when a tail candidate exists.
    pub correction_shortcut: bool,
    /// Append accepted correction pairs to eval_cases.jsonl. Off by default.
    pub save_eval_cases: bool,
    /// Comma-separated process names where learning stays off, such as `keepass.exe`.
    pub learn_skip_apps: String,
}

impl Default for LearnSettings {
    fn default() -> Self {
        Self {
            word_shortcuts: false,
            correction_shortcut: false,
            save_eval_cases: false,
            learn_skip_apps: String::new(),
        }
    }
}
