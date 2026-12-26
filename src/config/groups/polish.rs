use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PolishSettings {
    /// `off`, `arabic` or `math`. Streaming drafts arrive as Chinese numerals.
    pub number_style: String,
    /// `off`, `known` or `always`. Joins `H T M L` into glossary spellings.
    pub join_letters: String,
    /// Also join leftover spaced capitals such as `X Y Z`.
    pub join_spaced_uppercase: bool,
    /// Extra abbreviations, comma separated, used by letter joining and hotwords.
    pub letter_words: String,
    /// Add a Chinese full stop when a finished sentence ends on a Han character.
    pub final_punctuation: bool,
    /// Prefer dictionary terms that already appear near the caret.
    pub context_hotwords: bool,
    /// Drop isolated spoken fillers on the finished sentence.
    pub remove_fillers: bool,
    /// Drop a short value the speaker explicitly takes back.
    pub speech_repair: bool,
    /// Format the current draft during a mid-utterance pause. Off by default.
    pub pause_precompute: bool,
    /// Feed a longer decoder silence after release when the last syllable is unstable.
    pub conservative_tail: bool,
}

impl Default for PolishSettings {
    fn default() -> Self {
        Self {
            number_style: "math".to_string(),
            join_letters: "known".to_string(),
            join_spaced_uppercase: false,
            letter_words: String::new(),
            final_punctuation: true,
            context_hotwords: true,
            remove_fillers: false,
            speech_repair: false,
            pause_precompute: false,
            conservative_tail: false,
        }
    }
}
