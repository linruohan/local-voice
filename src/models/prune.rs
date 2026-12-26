use std::fs;

use super::{Store, UNUSED_HF_REPOS, XASR_ARCHIVE_FILE, XASR_DIR_NAME};

impl Store {
    /// Drop install leftovers after the hashed files are in place: the X-ASR
    /// archive, its extracted copy, and unused HuggingFace pulls from earlier
    /// streaming models. Live models stay in `asr/`.
    pub fn prune_install_cache(&self) {
        self.prune_streaming_cache();
        self.prune_unused_hf_cache();
    }

    /// Drop the download archive and extracted copy after the hashed files
    /// are installed. The live models stay in `asr/`.
    pub fn prune_streaming_cache(&self) {
        if !self.ready_for_streaming() {
            return;
        }
        let cache = self.models_dir().join("cache").join("x-asr");
        let archive = cache.join(XASR_ARCHIVE_FILE);
        let extracted = cache.join(XASR_DIR_NAME);
        let _ = fs::remove_file(&archive);
        let _ = fs::remove_file(cache.join(format!("{XASR_ARCHIVE_FILE}.part")));
        if extracted.is_dir() {
            let _ = fs::remove_dir_all(&extracted);
        }
    }

    fn prune_unused_hf_cache(&self) {
        let hf = self.models_dir().join("cache").join("hf");
        for repo in UNUSED_HF_REPOS {
            let dir = hf.join(repo);
            if dir.is_dir() {
                let _ = fs::remove_dir_all(&dir);
            }
        }
        if hf.is_dir()
            && fs::read_dir(&hf)
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(false)
        {
            let _ = fs::remove_dir(&hf);
        }
    }
}
