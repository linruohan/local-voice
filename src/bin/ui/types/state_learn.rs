use std::time::Instant;

use local_voice::dictionary::Dictionary;

use super::super::CorrectionTarget;

pub(crate) struct LearnSession {
    pub(crate) dictionary_rows: Vec<(String, String)>,
    pub(crate) new_term: String,
    pub(crate) new_variant: String,
    pub(crate) last_edit: Option<Instant>,
    pub(crate) snippets: local_voice::snippets::SnippetBook,
    pub(crate) literals: local_voice::literal::LiteralBook,
    pub(crate) new_literal_from: String,
    pub(crate) new_literal_to: String,
    pub(crate) new_trigger: String,
    pub(crate) new_body: String,
    pub(crate) trial_text: String,
    pub(crate) trial_result: String,
    pub(crate) trial_hits: usize,
    pub(crate) correction: Option<CorrectionTarget>,
    pub(crate) correction_suggestions: Vec<String>,
    pub(crate) new_alias: String,
    pub(crate) dict_path: String,
    pub(crate) import_backup: Option<Dictionary>,
    pub(crate) import_replace: bool,
    pub(crate) conflict_variant: String,
    pub(crate) temp_words: local_voice::words::TempWords,
}
