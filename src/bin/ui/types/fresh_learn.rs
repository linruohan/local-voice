use std::path::PathBuf;

use local_voice::models::Store;

use super::{BackgroundJob, CaptureTarget, LearnSession, ModelJobs};

impl LearnSession {
    pub(crate) fn fresh(
        snippets: local_voice::snippets::SnippetBook,
        literals: local_voice::literal::LiteralBook,
        dict_path: String,
    ) -> Self {
        Self {
            dictionary_rows: Vec::new(),
            new_term: String::new(),
            new_variant: String::new(),
            last_edit: None,
            snippets,
            literals,
            new_literal_from: String::new(),
            new_literal_to: String::new(),
            new_trigger: String::new(),
            new_body: String::new(),
            trial_text: String::new(),
            trial_result: String::new(),
            trial_hits: 0,
            correction: None,
            correction_suggestions: Vec::new(),
            new_alias: String::new(),
            dict_path,
            import_backup: None,
            import_replace: false,
            conflict_variant: String::new(),
            temp_words: local_voice::words::TempWords::default(),
        }
    }
}

impl ModelJobs {
    pub(crate) fn fresh(
        store: Store,
        lib_dir: Option<PathBuf>,
        models: Vec<(&'static str, bool, bool)>,
        import_dir: String,
    ) -> Self {
        Self {
            store,
            lib_dir,
            sherpa_version: None,
            models,
            clips: [None, None, None],
            recorder: None,
            job: BackgroundJob::Idle,
            enroll_rx: None,
            download_rx: None,
            download_target: None,
            pending_deletes: Vec::new(),
            import_rx: None,
            import_dir,
            verify_rx: None,
            auto_verified: false,
            enroll_slot: None,
            capture_target: CaptureTarget::Hold,
            capture_rx: None,
            model_problem: None,
        }
    }
}
