use cpui_desktop::SingleInstance;
use local_voice::abi::{abi_offsets_ok, resolve_lib_dir};
use local_voice::config::{settings_path, Settings};
use local_voice::dictionary::Dictionary;
use local_voice::enroll;
use local_voice::models::Store;
use std::path::PathBuf;

use super::{
    default_import_dir, DictationRuntime, LearnSession, ModelJobs, Section, TypingSession, VoiceApp,
};

impl VoiceApp {
    pub(super) fn new(home: PathBuf, instance: Option<SingleInstance>) -> Self {
        let (settings, settings_problem) = Settings::load_reporting(&settings_path(&home));
        let store = Store::with_models_dir(home.clone(), settings.models_path(&home));
        store.prune_install_cache();
        let (dictionary, dictionary_problem) =
            Dictionary::load_reporting(&Dictionary::path_in(&home));
        let snippets = local_voice::snippets::SnippetBook::load(
            &local_voice::snippets::SnippetBook::path_in(&home),
        );
        let literals = local_voice::literal::LiteralBook::load(
            &local_voice::literal::LiteralBook::path_in(&home),
        );
        let lib_dir = resolve_lib_dir(None).ok();
        // The sherpa version is reported by the session once the engine has
        // loaded; no extra DLL load at startup.
        let models = store
            .statuses()
            .into_iter()
            .map(|(asset, installed)| (asset.file, installed, store.is_present(asset)))
            .collect();
        let devices = enroll::input_devices();
        let dict_path = home.join("dictionary-export.json").display().to_string();

        let mut app = Self {
            home,
            settings,
            dictionary,
            section: Section::Recognition,
            devices,
            device_options: Vec::new(),
            instance,
            tray: None,
            tray_tried: false,
            tray_recording: None,
            tray_paused: None,
            tray_tooltip: None,
            tray_mode: None,
            waker: None,
            status: settings_problem
                .clone()
                .or(dictionary_problem.clone())
                .unwrap_or_else(|| "空闲".to_string()),
            status_shown: String::new(),
            status_history: Vec::new(),
            saved: true,
            settings_stamp: None,
            dictionary_stamp: None,
            snippets_stamp: None,
            literals_stamp: None,
            runtime: DictationRuntime::fresh(),
            typing: TypingSession::fresh(),
            learn: LearnSession::fresh(snippets, literals, dict_path),
            jobs: ModelJobs::fresh(store, lib_dir, models, default_import_dir()),
        };
        app.jobs.pending_deletes = app.settings.models.pending_deletes.clone();
        app.rebuild_device_options();
        app.rebuild_dictionary_rows();
        app.settings.clamp();
        app.refresh_file_stamps();
        if !abi_offsets_ok() {
            app.jobs.model_problem = Some(
                "sherpa DLL 与程序的结构定义不匹配，请用 scripts/fetch-sherpa.ps1 重新获取"
                    .to_string(),
            );
            app.status = "DLL 版本不匹配".to_string();
        }
        app.runtime.engine_key = app.settings.engine_key();
        if let (Some(settings_problem), Some(dictionary_problem)) =
            (settings_problem, dictionary_problem)
        {
            app.status = format!("{settings_problem}；{dictionary_problem}");
        }
        app
    }
}
