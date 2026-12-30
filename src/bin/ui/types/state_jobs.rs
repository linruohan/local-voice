use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use local_voice::enroll::Recorder;
use local_voice::models::Store;

use super::super::{BackgroundJob, CaptureTarget, EnrollMsg};

/// Per-file verification results (`(file name, ok)`), or an error text.
pub(crate) type VerifyResult = Result<Vec<(String, bool)>, String>;
/// Channel the background model verification reports on.
pub(crate) type VerifyRx = Receiver<VerifyResult>;

pub(crate) struct ModelJobs {
    pub(crate) store: Store,
    pub(crate) lib_dir: Option<PathBuf>,
    pub(crate) sherpa_version: Option<String>,
    pub(crate) models: Vec<(&'static str, bool, bool)>,
    pub(crate) clips: [Option<Vec<f32>>; 3],
    pub(crate) recorder: Option<Recorder>,
    pub(crate) job: BackgroundJob,
    pub(crate) enroll_rx: Option<Receiver<EnrollMsg>>,
    pub(crate) download_rx: Option<Receiver<String>>,
    pub(crate) download_target: Option<String>,
    pub(crate) pending_deletes: Vec<String>,
    pub(crate) import_rx: Option<Receiver<Result<Vec<String>, String>>>,
    pub(crate) import_dir: String,
    pub(crate) verify_rx: Option<VerifyRx>,
    pub(crate) auto_verified: bool,
    pub(crate) enroll_slot: Option<usize>,
    pub(crate) capture_target: CaptureTarget,
    pub(crate) capture_rx: Option<Receiver<std::result::Result<String, String>>>,
    pub(crate) model_problem: Option<String>,
}
