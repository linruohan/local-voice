use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TypingSettings {
    pub type_at_cursor: bool,
    /// When a control does not expose its selection, copy it temporarily.
    pub selection_clipboard: bool,
    /// Show the microphone badge beside the cursor while recording.
    pub recording_indicator: bool,
    /// Opacity of the recording badge, from 0.30 to 1.00.
    pub recording_indicator_opacity: f32,
    /// Relaunch through UAC on startup so typing into elevated windows works.
    /// Off by default; the tray keeps a manual "restart as administrator".
    pub auto_elevate: bool,
}

impl Default for TypingSettings {
    fn default() -> Self {
        Self {
            type_at_cursor: true,
            selection_clipboard: true,
            recording_indicator: true,
            recording_indicator_opacity: 0.70,
            auto_elevate: false,
        }
    }
}
