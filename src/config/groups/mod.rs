mod engine;
mod keys;
mod learn;
mod models;
mod polish;
mod typing;

pub use engine::EngineSettings;
pub use keys::KeySettings;
pub use learn::LearnSettings;
pub use models::ModelSettings;
pub use polish::PolishSettings;
pub use typing::TypingSettings;

use super::Settings;

impl Default for Settings {
    fn default() -> Self {
        Self {
            engine: EngineSettings::default(),
            keys: KeySettings::default(),
            polish: PolishSettings::default(),
            typing: TypingSettings::default(),
            learn: LearnSettings::default(),
            models: ModelSettings::default(),
        }
    }
}
