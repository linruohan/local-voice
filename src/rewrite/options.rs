#[derive(Debug, Clone, PartialEq)]
pub struct PolishOptions {
    pub number_style: String,
    pub join_letters: String,
    pub final_punctuation: bool,
    pub join_spaced_uppercase: bool,
    pub letter_words: Vec<String>,
    pub letter_hotwords: bool,
    /// Drop isolated fillers such as `呃，` on the final text only.
    pub remove_fillers: bool,
    /// After an explicit correction, keep the final conclusion compared with the earlier clause.
    pub speech_repair: bool,
    /// Exact replacements applied after dictionary correction.
    pub literals: Vec<(String, String)>,
}

impl Default for PolishOptions {
    fn default() -> Self {
        Self {
            number_style: "math".to_string(),
            join_letters: "known".to_string(),
            final_punctuation: true,
            join_spaced_uppercase: false,
            letter_words: Vec::new(),
            letter_hotwords: true,
            remove_fillers: false,
            speech_repair: false,
            literals: Vec::new(),
        }
    }
}

impl PolishOptions {
    pub fn from_settings(settings: &crate::config::Settings) -> Self {
        Self {
            number_style: settings.polish.number_style.clone(),
            join_letters: settings.polish.join_letters.clone(),
            final_punctuation: settings.polish.final_punctuation,
            join_spaced_uppercase: settings.polish.join_spaced_uppercase,
            letter_words: settings.letter_word_list(),
            letter_hotwords: settings.engine.letter_hotwords,
            remove_fillers: settings.polish.remove_fillers,
            speech_repair: settings.polish.speech_repair,
            literals: Vec::new(),
        }
    }

    pub fn load(home: &std::path::Path, settings: &crate::config::Settings) -> Self {
        let mut options = Self::from_settings(settings);
        options.literals =
            crate::literal::LiteralBook::load(&crate::literal::LiteralBook::path_in(home)).pairs();
        options
    }
}
