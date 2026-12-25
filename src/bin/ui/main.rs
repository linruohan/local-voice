#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpui::{App, AppControl, Bitmap, Options, Ui, Waker, Window};
use cpui_desktop::{Acquired, SingleInstance, Tray, TrayEvent};
use local_voice::abi::{abi_offsets_ok, resolve_lib_dir};
use local_voice::audio::TARGET_RATE;
use local_voice::config::{settings_path, Settings};
use local_voice::dictionary::{Change, Dictionary};
use local_voice::enroll::{self, Recorder};
use local_voice::hotkey::{HoldEvent, HoldListener, KeySpec};
use local_voice::insert;
use local_voice::mic::{Event, Session};
use local_voice::models::{asset, Role, Store};

mod indicator;
mod session;
mod tray;
mod view;

const APP_ID: &str = "dev.cindy.LocalVoice";
const WINDOW: Window = Window::MAIN;

fn file_stamp(path: &std::path::Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    Some((modified, meta.len()))
}

const PASSAGES: [&str; 3] = [
    "今天上午我先整理一下这周的工作安排，下午再把需要讨论的问题列出来，发给大家提前看看。",
    "如果明天的天气不错，我们可以早点出发，路上顺便买些水果和零食，中午就在公园里吃饭。",
    "请帮我把这段内容改得更简洁一些，保留关键数字和结论，然后用三到五句话总结一下重点。",
];
const MENU_OPEN: &str = "open";
const MENU_QUIT: &str = "quit";
const MENU_RESTART_ELEVATED: &str = "restart-elevated";
const MENU_PAUSE: &str = "pause";
const MENU_OPEN_HOME: &str = "open-home";
const MENU_CANCEL: &str = "cancel";
const MENU_MODE: &str = "mode";

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureTarget {
    Hold,
    Correct,
    Snippet,
}

#[derive(Clone, Copy)]
enum WordAction {
    Remember,
    Temporary,
    Forget,
}
/// Keep only the most recent characters of the recognition history, so the
/// learning diff and the UI stay fast during long sessions.
const MAX_HISTORY_CHARS: usize = 4_000;
/// After this much silence following a manual edit, auto-learn writes the
/// difference into the dictionary without needing the button.
const AUTO_LEARN_DELAY: Duration = Duration::from_secs(2);
/// Wait for the typed final to land before watching the field.
const FIELD_SETTLE: Duration = Duration::from_millis(800);
/// Watch a native field for a manual edit of the last utterance.
const FIELD_WATCH: Duration = Duration::from_secs(12);

enum TypeCmd {
    Reset,
    Live(String),
    Commit(String),
    Replace { previous: String, next: String },
}

struct TypeJob {
    generation: u64,
    command: TypeCmd,
}

#[derive(Default)]
struct StopNoticeGate {
    notified: Option<String>,
}

impl StopNoticeGate {
    fn session_started(&mut self) {
        self.notified = None;
    }

    fn allow(&mut self, message: &str, had_session: bool) -> bool {
        if !had_session || message.is_empty() {
            return false;
        }
        if self.notified.as_deref() == Some(message) {
            return false;
        }
        self.notified = Some(message.to_string());
        true
    }
}

#[derive(Clone)]
struct CorrectionTarget {
    hwnd: isize,
    start: usize,
    end: usize,
    native: bool,
    original: String,
}

struct FieldWatch {
    until: Instant,
    hwnd: isize,
    before: String,
    spoken: String,
    print: local_voice::field::SpanPrint,
    stable: local_voice::field::StableEdit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Recognition,
    HoldKey,
    Dictionary,
    Snippets,
    Voiceprint,
    Models,
}

impl Section {
    const ALL: [Section; 6] = [
        Section::Recognition,
        Section::HoldKey,
        Section::Dictionary,
        Section::Snippets,
        Section::Voiceprint,
        Section::Models,
    ];

    fn label(&self) -> &'static str {
        match self {
            Section::Recognition => "识别",
            Section::HoldKey => "按键设置",
            Section::Dictionary => "个人词库",
            Section::Snippets => "语音模板",
            Section::Voiceprint => "声纹",
            Section::Models => "模型",
        }
    }
}

enum EnrollMsg {
    Done(PathBuf, usize, usize),
    Failed(String),
}

struct VoiceApp {
    home: PathBuf,
    settings: Settings,
    dictionary: Dictionary,
    dictionary_rows: Vec<(String, String)>,
    store: Store,
    lib_dir: Option<PathBuf>,
    sherpa_version: Option<String>,
    models: Vec<(&'static str, bool, bool)>,
    section: Section,
    devices: Vec<String>,
    device_options: Vec<(String, String)>,
    clips: [Option<Vec<f32>>; 3],
    recorder: Option<Recorder>,
    enrolling: bool,
    enroll_rx: Option<Receiver<EnrollMsg>>,
    downloading: bool,
    download_rx: Option<Receiver<String>>,
    importing: bool,
    import_rx: Option<Receiver<Result<Vec<String>, String>>>,
    import_dir: String,
    verifying: bool,
    verify_rx: Option<Receiver<Result<Vec<(String, bool)>, String>>>,
    auto_verified: bool,
    enroll_slot: Option<usize>,
    type_tx: Option<mpsc::Sender<TypeJob>>,
    type_rx: Option<Receiver<Result<(), String>>>,
    type_focus: isize,
    type_control: isize,
    type_target: Arc<(
        std::sync::atomic::AtomicIsize,
        std::sync::atomic::AtomicIsize,
    )>,
    type_native: Arc<Mutex<Option<(isize, String)>>>,
    type_generation: Arc<std::sync::atomic::AtomicU64>,
    live_type_ok: bool,
    live_draft: local_voice::stability::Draft,
    instance: Option<SingleInstance>,
    tray: Option<Tray>,
    tray_tried: bool,
    tray_recording: Option<bool>,
    tray_paused: Option<bool>,
    tray_tooltip: Option<String>,
    paused: bool,
    session: Option<Arc<Session>>,
    receiver: Option<Receiver<Event>>,
    waker: Option<Waker>,
    hotkey: Option<HoldListener>,
    hotkey_events: Option<Receiver<HoldEvent>>,
    hotkey_name: Option<String>,
    hotkey_retry_at: Option<Instant>,
    recording: bool,
    capturing: bool,
    capture_target: CaptureTarget,
    capture_rx: Option<Receiver<std::result::Result<String, String>>>,
    uipi_checked_at: Instant,
    uipi_warned: bool,
    model_problem: Option<String>,
    show_indicator: bool,
    indicator: Option<indicator::Overlay>,
    mic_source: bool,
    ready: bool,
    partial: String,
    last: String,
    corrected: String,
    corrected_dirty: bool,
    corrected_mirror: String,
    status: String,
    saved: bool,
    new_term: String,
    new_variant: String,
    last_edit: Option<Instant>,
    session_signature: String,
    last_activity: Instant,
    snippets: local_voice::snippets::SnippetBook,
    literals: local_voice::literal::LiteralBook,
    new_literal_from: String,
    new_literal_to: String,
    new_trigger: String,
    new_body: String,
    trial_text: String,
    trial_result: String,
    trial_hits: usize,
    last_typed: String,
    last_field: Option<isize>,
    redo_mode: bool,
    snippet_mode: bool,
    correction: Option<CorrectionTarget>,
    correction_suggestions: Vec<String>,
    new_alias: String,
    dict_path: String,
    field_watch: Option<FieldWatch>,
    watch_arm: Option<(Instant, isize, String)>,
    import_backup: Option<Dictionary>,
    import_replace: bool,
    conflict_variant: String,
    post_final_hint: Option<(String, String)>,
    post_final_until: Option<Instant>,
    settings_stamp: Option<(u64, u64)>,
    dictionary_stamp: Option<(u64, u64)>,
    snippets_stamp: Option<(u64, u64)>,
    literals_stamp: Option<(u64, u64)>,
    temp_words: local_voice::words::TempWords,
    discard_result: bool,
    tray_mode: Option<String>,
    recent_said: Vec<(String, Instant, String)>,
    stop_notice: StopNoticeGate,
}

impl VoiceApp {
    fn new(home: PathBuf, instance: Option<SingleInstance>) -> Self {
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
        let sherpa_version = None;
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
            dictionary_rows: Vec::new(),
            store,
            lib_dir,
            sherpa_version,
            models,
            section: Section::Recognition,
            devices,
            device_options: Vec::new(),
            clips: [None, None, None],
            recorder: None,
            enrolling: false,
            enroll_rx: None,
            downloading: false,
            download_rx: None,
            importing: false,
            import_rx: None,
            import_dir: default_import_dir(),
            verifying: false,
            verify_rx: None,
            auto_verified: false,
            enroll_slot: None,
            type_tx: None,
            type_rx: None,
            type_focus: 0,
            type_control: 0,
            type_target: Arc::new((
                std::sync::atomic::AtomicIsize::new(0),
                std::sync::atomic::AtomicIsize::new(0),
            )),
            type_native: Arc::new(Mutex::new(None)),
            type_generation: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            live_type_ok: true,
            live_draft: local_voice::stability::Draft::default(),
            instance,
            tray: None,
            tray_tried: false,
            tray_recording: None,
            tray_paused: None,
            tray_tooltip: None,
            paused: false,
            session: None,
            receiver: None,
            waker: None,
            hotkey: None,
            hotkey_events: None,
            hotkey_name: None,
            hotkey_retry_at: None,
            recording: false,
            capturing: false,
            capture_target: CaptureTarget::Hold,
            capture_rx: None,
            uipi_checked_at: Instant::now(),
            uipi_warned: false,
            model_problem: None,
            show_indicator: false,
            indicator: None,
            mic_source: false,
            ready: false,
            partial: String::new(),
            last: String::new(),
            corrected: String::new(),
            corrected_dirty: false,
            corrected_mirror: String::new(),
            status: settings_problem
                .clone()
                .or(dictionary_problem.clone())
                .unwrap_or_else(|| "空闲".to_string()),
            saved: true,
            new_term: String::new(),
            new_variant: String::new(),
            last_edit: None,
            session_signature: String::new(),
            last_activity: Instant::now(),
            snippets,
            literals,
            new_literal_from: String::new(),
            new_literal_to: String::new(),
            new_trigger: String::new(),
            new_body: String::new(),
            trial_text: String::new(),
            trial_result: String::new(),
            trial_hits: 0,
            last_typed: String::new(),
            last_field: None,
            redo_mode: false,
            snippet_mode: false,
            correction: None,
            correction_suggestions: Vec::new(),
            new_alias: String::new(),
            dict_path,
            field_watch: None,
            watch_arm: None,
            import_backup: None,
            import_replace: false,
            conflict_variant: String::new(),
            post_final_hint: None,
            post_final_until: None,
            settings_stamp: None,
            dictionary_stamp: None,
            snippets_stamp: None,
            literals_stamp: None,
            temp_words: local_voice::words::TempWords::default(),
            discard_result: false,
            tray_mode: None,
            recent_said: Vec::new(),
            stop_notice: StopNoticeGate::default(),
        };
        app.rebuild_device_options();
        app.rebuild_dictionary_rows();
        app.settings.clamp();
        app.refresh_file_stamps();
        if !abi_offsets_ok() {
            app.model_problem = Some(
                "sherpa DLL 与程序的结构定义不匹配，请用 scripts/fetch-sherpa.ps1 重新获取"
                    .to_string(),
            );
            app.status = "DLL 版本不匹配".to_string();
        }
        app.session_signature = app.session_signature();
        if let (Some(settings_problem), Some(dictionary_problem)) =
            (settings_problem, dictionary_problem)
        {
            app.status = format!("{settings_problem}；{dictionary_problem}");
        }
        app
    }

    pub fn rebuild_device_options(&mut self) {
        self.device_options = std::iter::once(("".to_string(), "系统默认".to_string()))
            .chain(self.devices.iter().map(|name| (name.clone(), name.clone())))
            .collect();
    }

    fn refresh_models(&mut self) {
        self.models = self
            .store
            .statuses()
            .into_iter()
            .map(|(asset, installed)| (asset.file, installed, self.store.is_present(asset)))
            .collect();
    }

    fn missing_models(&self) -> usize {
        self.models
            .iter()
            .filter(|(file, installed, present)| {
                !*installed && !*present && self.model_required(file)
            })
            .count()
    }

    fn unverified_models(&self) -> usize {
        self.models
            .iter()
            .filter(|(file, installed, present)| {
                !*installed && *present && self.model_required(file)
            })
            .count()
    }

    fn model_required(&self, file: &str) -> bool {
        local_voice::models::Store::required_for_dictation(
            self.settings.use_voiceprint,
            self.settings.streaming(),
        )
        .any(|asset| asset.file == file)
    }

    fn mark_settings_dirty(&mut self) {
        self.saved = false;
    }

    pub fn rebuild_dictionary_rows(&mut self) {
        self.dictionary_rows = self
            .dictionary
            .entries
            .iter()
            .map(|entry| {
                let mut parts = entry.variants.clone();
                for alias in &entry.aliases {
                    parts.push(format!("候选:{alias}"));
                }
                let variants = if parts.is_empty() {
                    "—".to_string()
                } else {
                    parts.join("，")
                };
                (entry.term.clone(), variants)
            })
            .collect();
    }

    fn record_eval_cases(&self, outcome: &local_voice::dictionary::LearnOutcome) {
        if !self.settings.save_eval_cases {
            return;
        }
        for change in &outcome.applied {
            let _ =
                local_voice::eval::append_eval_case(&self.home, &change.from, &change.to, false);
        }
        for change in &outcome.undone {
            let _ = local_voice::eval::append_eval_case(&self.home, &change.from, &change.to, true);
        }
    }

    fn remember_recent(&mut self, text: &str) {
        let app = local_voice::field::foreground_app();
        if !self.learning_allowed(&app) {
            self.recent_said.clear();
            return;
        }
        let tail: String = text
            .chars()
            .rev()
            .take(60)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if tail.trim().is_empty() {
            return;
        }
        self.recent_said
            .retain(|(known, at, _)| known == &app && at.elapsed() < Duration::from_secs(300));
        self.recent_said.push((app, Instant::now(), tail));
        if self.recent_said.len() > 2 {
            let extra = self.recent_said.len() - 2;
            self.recent_said.drain(..extra);
        }
    }

    fn learning_allowed(&self, app: &str) -> bool {
        self.dictionary.auto_learn && !app.trim().is_empty() && !self.settings.learn_skipped(app)
    }

    fn recent_terms(&self, app: &str) -> Vec<String> {
        if !self.learning_allowed(app) {
            return Vec::new();
        }
        let mut nearby = String::new();
        for (known, at, text) in &self.recent_said {
            if known == app && at.elapsed() < Duration::from_secs(300) {
                nearby.push_str(text);
            }
        }
        local_voice::field::context_terms(&nearby, &self.dictionary.hotword_terms(), 8)
    }

    fn save_dictionary(&mut self) {
        self.import_backup = None;
        self.rebuild_dictionary_rows();
        match self.dictionary.save(&Dictionary::path_in(&self.home)) {
            Ok(()) => {
                // Hot-swap into the running session: corrections apply to the
                // very next partial/segment without reloading any model.
                if let Some(session) = &self.session {
                    session.set_dictionary(self.dictionary.clone());
                }
                self.dictionary_stamp = file_stamp(&Dictionary::path_in(&self.home));
                self.status = "词库已保存，已实时生效".to_string();
            }
            Err(error) => self.status = format!("词库保存失败：{error}"),
        }
    }

    /// After a learn pass, follow the raw recognition again until the next
    /// manual edit.
    fn sync_corrected_to_last(&mut self) {
        self.corrected = self.last.clone();
        self.corrected_mirror = self.corrected.clone();
        self.corrected_dirty = false;
    }

    /// Auto-learn: once the user has left the correction box alone for a
    /// moment, write the accepted differences into the dictionary. A button
    /// for the same action still exists; this just removes the need to click
    /// it. Classified feedback matches the manual flow.
    fn poll_auto_learn(&mut self) {
        if !self.dictionary.auto_learn || !self.corrected_dirty || self.last.is_empty() {
            return;
        }
        if self
            .settings
            .learn_skipped(&local_voice::field::foreground_app())
        {
            return;
        }
        let Some(edited_at) = self.last_edit else {
            return;
        };
        if edited_at.elapsed() < AUTO_LEARN_DELAY {
            return;
        }
        let outcome = self.dictionary.learn_outcome(&self.last, &self.corrected);
        self.record_eval_cases(&outcome);
        if !outcome.applied.is_empty() || !outcome.pending.is_empty() || !outcome.undone.is_empty()
        {
            self.save_dictionary();
        }
        if !outcome.applied.is_empty() {
            self.status = format!("已确认并生效 {}", summarize_changes(&outcome.applied));
            self.sync_corrected_to_last();
        } else if !outcome.undone.is_empty() {
            self.status = format!("已撤销 {}", summarize_changes(&outcome.undone));
            self.sync_corrected_to_last();
        } else if !outcome.pending.is_empty() {
            self.status = format!(
                "已记下候选 {}，再改一次才会生效",
                summarize_changes(&outcome.pending)
            );
            self.sync_corrected_to_last();
        } else if !outcome.known.is_empty() {
            self.status = format!(
                "这处差别词库已经记过了：{}",
                summarize_changes(&outcome.known)
            );
            self.sync_corrected_to_last();
        } else {
            // Nothing learnable (punctuation-only edits, for example); sync
            // quietly instead of nagging.
            self.sync_corrected_to_last();
        }
    }

    fn reset_hotkey(&mut self) {
        self.hotkey = None;
        self.hotkey_events = None;
        self.hotkey_name = None;
        self.hotkey_retry_at = None;
    }

    fn defer_hotkey_retry(&mut self) {
        self.hotkey_retry_at = Some(Instant::now() + Duration::from_secs(5));
    }

    fn ensure_hotkey(&mut self) {
        if self.paused || !self.settings.hold_to_talk {
            self.reset_hotkey();
            return;
        }
        // A registered listener stays valid until something explicitly resets
        // it; re-parsing here would leak memory every frame.
        if self.hotkey.is_some() {
            return;
        }
        if self
            .hotkey_retry_at
            .is_some_and(|retry_at| Instant::now() < retry_at)
        {
            return;
        }
        let spec = match KeySpec::parse(&self.settings.hold_key) {
            Ok(spec) => spec,
            Err(error) => {
                self.status = format!("按键无法识别：{error}");
                self.defer_hotkey_retry();
                return;
            }
        };
        let label = spec.label().to_string();
        self.hotkey = None;
        self.hotkey_events = None;
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let correct = KeySpec::parse(&self.settings.correct_key).ok();
        let snippet = KeySpec::parse(&self.settings.snippet_key).ok();
        local_voice::hotkey::set_word_shortcuts(self.settings.word_shortcuts);
        local_voice::hotkey::set_correction_shortcut(self.settings.correction_shortcut);
        let result = HoldListener::start_watch(spec, correct, snippet, move |event| {
            let _ = sender.send(event);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
        match result {
            Ok(listener) => {
                log_line(&self.home, &format!("hotkey registered {label}"));
                self.hotkey = Some(listener);
                self.hotkey_events = Some(receiver);
                self.hotkey_name = Some(label.clone());
                self.hotkey_retry_at = None;
                self.status = format!("按住 {label} 说话");
            }
            Err(error) => {
                log_line(&self.home, &format!("hotkey failed: {error}"));
                self.status = format!("无法注册按键：{error}");
                self.hotkey_name = None;
                self.defer_hotkey_retry();
            }
        }
    }

    fn poll_events(&mut self) {
        self.poll_user_activity();
        self.flush_stable_draft();
        self.poll_field_edit();
        self.poll_timeout_diag();
        self.poll_desktop();
        self.poll_recent_scope();
        let Some(receiver) = &self.receiver else {
            return;
        };
        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push(event);
        }
        for event in events {
            match event {
                Event::Ready => {
                    log_line(&self.home, "engine ready");
                    self.ready = true;
                    self.last_activity = Instant::now();
                    if self.recording {
                        self.status = "正在听…".to_string();
                    } else {
                        self.status = "就绪".to_string();
                    }
                }
                Event::Status(message) => {
                    log_line(&self.home, &format!("status: {message}"));
                    if message == "模型已卸载" {
                        self.ready = false;
                    }
                    self.status = message;
                }
                Event::Partial(text) => {
                    if self.discard_result {
                        continue;
                    }
                    if self.mic_source
                        && self.settings.type_at_cursor
                        && self.live_type_ok
                        && !self.redo_mode
                        && !self.snippet_mode
                    {
                        if let Some(stable) = self.live_draft.observe(&text, Instant::now()) {
                            self.type_live(&stable);
                        } else if self.live_draft.pending() {
                            self.schedule_stable_flush();
                        }
                    }
                    self.partial = text;
                }
                Event::Final(text) => {
                    if self.discard_result {
                        let _ = local_voice::mic::take_last_final_repaired();
                        self.live_draft.reset();
                        self.partial.clear();
                        continue;
                    }
                    let committed = self.live_draft.commit(&text);
                    let repaired = local_voice::mic::take_last_final_repaired();
                    if self.snippet_mode {
                        self.snippet_mode = false;
                        if let Some(body) = self.snippets.expand(&committed) {
                            if self.mic_source && self.settings.type_at_cursor {
                                self.enqueue_type(TypeCmd::Commit(body.clone()));
                            }
                            self.status = "已插入模板".to_string();
                        } else {
                            self.status = "没有匹配的模板口令".to_string();
                        }
                    } else if self.redo_mode {
                        self.redo_mode = false;
                        if self.mic_source
                            && self.settings.type_at_cursor
                            && !committed.is_empty()
                            && self.can_replace_last()
                        {
                            self.enqueue_type(TypeCmd::Replace {
                                previous: self.last_typed.clone(),
                                next: committed.clone(),
                            });
                            self.last_typed = committed.clone();
                            self.status = "已用重说结果替换上一段".to_string();
                        } else {
                            self.status = "重说未替换，上一段仍保留".to_string();
                        }
                    } else if self.mic_source
                        && self.settings.type_at_cursor
                        && !committed.is_empty()
                    {
                        if insert::foreground_blocks_typing() {
                            log_line(&self.home, "typing blocked: target window is elevated");
                            self.status =
                                "目标窗口以管理员身份运行，请在托盘菜单选择「以管理员身份重启」"
                                    .to_string();
                        } else if self.live_type_ok
                            && insert::target_still_focused(self.type_focus, self.type_control)
                            && local_voice::field::write_block(self.type_control).is_none()
                            && native_watch_ok(&self.type_native, self.type_control).is_ok()
                        {
                            self.enqueue_type(TypeCmd::Commit(committed.clone()));
                            self.last_typed = committed.clone();
                            self.last_field = local_voice::field::snapshot_focus()
                                .filter(|snapshot| snapshot.native)
                                .map(|snapshot| snapshot.hwnd);
                            if let Some(hwnd) = self.last_field {
                                if !repaired {
                                    self.watch_arm =
                                        Some((Instant::now(), hwnd, committed.clone()));
                                    self.schedule_field_watch();
                                }
                            }
                            self.post_final_hint = self.dictionary.find_tail_variant(&committed);
                            self.post_final_until = self
                                .post_final_hint
                                .as_ref()
                                .map(|_| Instant::now() + FIELD_WATCH);
                            if let Some((wrong, right)) = &self.post_final_hint {
                                self.status = if self.settings.correction_shortcut
                                    && self.dictionary.auto_learn
                                {
                                    format!("定稿里有「{wrong}」，可按 Ctrl+Alt+F8 改成 {right}")
                                } else {
                                    format!("定稿里有「{wrong}」，可改成 {right}")
                                };
                            }
                        } else if self.live_type_ok {
                            self.live_type_ok = false;
                            self.status = if let Some(reason) =
                                local_voice::field::write_block(self.type_control)
                            {
                                reason.to_string()
                            } else if let Err(reason) =
                                native_watch_ok(&self.type_native, self.type_control)
                            {
                                reason.to_string()
                            } else {
                                "焦点已离开或读不到，停止上屏".to_string()
                            };
                        }
                    } else if self.mic_source && self.settings.type_at_cursor {
                        self.enqueue_type(TypeCmd::Commit(String::new()));
                    }
                    if !text.is_empty() {
                        if self.corrected != self.corrected_mirror {
                            // 用户改过但还没学习，不要把手改覆盖掉。
                            self.corrected_dirty = true;
                        }
                        append_history(&mut self.last, &text);
                        if self.corrected_dirty {
                            append_history(&mut self.corrected, &text);
                        } else {
                            self.corrected = self.last.clone();
                        }
                        self.corrected_mirror = self.corrected.clone();
                        self.last_edit = Some(Instant::now());
                    }
                    if !committed.is_empty() && self.dictionary.touch_terms(&committed) {
                        self.save_dictionary();
                    }
                    if !committed.is_empty() {
                        self.remember_recent(&committed);
                    }
                    self.partial.clear();
                }
                Event::Error(message) => {
                    log_line(&self.home, &format!("error: {message}"));
                    self.status = message;
                }
                Event::Version(version) => {
                    self.sherpa_version = Some(version);
                }
                Event::Stopped => {
                    log_line(&self.home, "capture stopped");
                    // A late Stopped from the previous turn must not hide the
                    // indicator of a capture that has already started again.
                    let still_recording = self
                        .session
                        .as_ref()
                        .map(|session| session.is_recording())
                        .unwrap_or(false);
                    if still_recording {
                        continue;
                    }
                    self.recording = false;
                    self.show_indicator = false;
                    if self.discard_result {
                        self.discard_result = false;
                        if self.stop_notice.allow("已取消这次听写", true) {
                            self.status = "已取消这次听写".to_string();
                        }
                    } else if self.status.starts_with("正在听") {
                        self.status = "已停止".to_string();
                    }
                }
            }
        }
    }

    fn poll_background(&mut self) {
        if let Some(receiver) = &self.import_rx {
            let mut result = None;
            while let Ok(value) = receiver.try_recv() {
                result = Some(value);
            }
            if let Some(result) = result {
                self.importing = false;
                self.import_rx = None;
                self.refresh_models();
                if self.recording || self.recorder.is_some() {
                    self.session_signature.clear();
                } else {
                    self.reset_session();
                }
                match result {
                    Ok(imported) => {
                        self.model_problem = None;
                        self.status = if imported.is_empty() {
                            "没有导入到匹配的模型".to_string()
                        } else {
                            format!("已导入 {} 个模型", imported.len())
                        };
                    }
                    Err(error) => {
                        self.model_problem = Some(format!("模型导入失败：{error}"));
                        self.status = "模型导入失败".to_string();
                    }
                }
            }
        }

        if let Some(receiver) = &self.download_rx {
            let mut lines = Vec::new();
            while let Ok(line) = receiver.try_recv() {
                lines.push(line);
            }
            for line in lines {
                if line == "done" {
                    self.downloading = false;
                    self.download_rx = None;
                    self.refresh_models();
                    if self.recording || self.recorder.is_some() {
                        self.session_signature.clear();
                    } else {
                        self.reset_session();
                    }
                    self.model_problem = None;
                    let need_speaker = self.settings.use_voiceprint;
                    let speaker_missing = !self.store.is_installed(asset(Role::Speaker));
                    self.status = if !need_speaker && speaker_missing {
                        "听写模型已就绪；声纹模型仍需导入".to_string()
                    } else {
                        "模型已就绪".to_string()
                    };
                } else if let Some(message) = line.strip_prefix("error: ") {
                    self.downloading = false;
                    self.download_rx = None;
                    self.model_problem = Some(format!("模型下载失败：{message}"));
                    self.status = "模型下载失败".to_string();
                } else {
                    self.status = line;
                }
            }
        }

        if let Some(receiver) = &self.capture_rx {
            let mut result = None;
            while let Ok(value) = receiver.try_recv() {
                result = Some(value);
            }
            if let Some(result) = result {
                self.capturing = false;
                self.capture_rx = None;
                match result {
                    Ok(label) => {
                        match self.capture_target {
                            CaptureTarget::Hold => self.settings.hold_key = label.clone(),
                            CaptureTarget::Correct => self.settings.correct_key = label.clone(),
                            CaptureTarget::Snippet => self.settings.snippet_key = label.clone(),
                        }
                        self.mark_settings_dirty();
                        self.reset_hotkey();
                        self.status = format!("按键改为 {label}");
                    }
                    Err(error) => {
                        self.status = format!("按键捕获失败：{error}");
                    }
                }
            }
        }

        if let Some(receiver) = &self.type_rx {
            let mut results = Vec::new();
            while let Ok(result) = receiver.try_recv() {
                results.push(result);
            }
            for result in results {
                if let Err(error) = result {
                    log_line(&self.home, &format!("typing failed: {error}"));
                    self.status = format!("无法输入到光标：{error}");
                }
            }
        }

        if let Some(receiver) = &self.verify_rx {
            let mut result = None;
            while let Ok(value) = receiver.try_recv() {
                result = Some(value);
            }
            if let Some(result) = result {
                self.apply_verify_result(result);
            }
        }

        if let Some(receiver) = &self.enroll_rx {
            let mut messages = Vec::new();
            while let Ok(message) = receiver.try_recv() {
                messages.push(message);
            }
            for message in messages {
                self.enrolling = false;
                self.enroll_rx = None;
                match message {
                    EnrollMsg::Done(path, dim, clips) => {
                        self.settings.voiceprint_path = path.display().to_string();
                        self.settings.use_voiceprint = true;
                        self.mark_settings_dirty();
                        self.clips = [None, None, None];
                        self.status = format!("声纹已保存（{dim} 维，{clips} 段）");
                    }
                    EnrollMsg::Failed(error) => {
                        self.status = format!("声纹生成失败：{error}");
                    }
                }
            }
        }
    }

    fn import_models(&mut self) {
        if self.importing || self.downloading || self.verifying {
            return;
        }
        let source = PathBuf::from(self.import_dir.trim());
        if source.as_os_str().is_empty() {
            self.status = "先填写要导入的目录".to_string();
            return;
        }
        let store =
            Store::with_models_dir(self.home.clone(), self.store.models_dir().to_path_buf());
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        self.importing = true;
        self.import_rx = Some(receiver);
        self.status = "正在导入模型…".to_string();
        std::thread::spawn(move || {
            let result = store
                .import_dir(&source)
                .map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    fn download_models(&mut self) {
        if self.downloading || self.importing || self.verifying {
            return;
        }
        let store =
            Store::with_models_dir(self.home.clone(), self.store.models_dir().to_path_buf());
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let sender2 = sender.clone();
        self.downloading = true;
        self.download_rx = Some(receiver);
        self.status = "正在从 HuggingFace 下载…".to_string();

        let need_speaker = self.settings.use_voiceprint;
        let streaming = self.settings.streaming();
        std::thread::spawn(move || {
            let result = store.download_hf(|file, done, total| {
                let message = if total > 0 {
                    let percent = done as f64 * 100.0 / total as f64;
                    format!(
                        "下载 {file} {percent:.0}%（{:.1}/{:.1} MB）",
                        done as f64 / 1_048_576.0,
                        total as f64 / 1_048_576.0
                    )
                } else {
                    format!("下载 {file} {:.1} MB", done as f64 / 1_048_576.0)
                };
                let _ = sender2.send(message);
                if let Some(waker) = &waker {
                    waker.wake();
                }
            });

            match result {
                Ok(_) => {
                    let failed: Vec<String> = store
                        .statuses()
                        .into_iter()
                        .filter(|(asset, installed)| {
                            !installed
                                && Store::required_for_dictation(need_speaker, streaming)
                                    .any(|required| required.file == asset.file)
                        })
                        .map(|(asset, _)| asset.file.to_string())
                        .collect();
                    if failed.is_empty() {
                        let _ = sender.send("done".to_string());
                    } else {
                        let _ = sender.send(format!(
                            "error: 模型不完整或校验失败：{}",
                            failed.join("，")
                        ));
                    }
                }
                Err(error) => {
                    let _ = sender.send(format!("error: {error:#}"));
                }
            }
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    fn finish_enroll_recording(&mut self) {
        let Some(index) = self.enroll_slot.take() else {
            if let Some(mut recorder) = self.recorder.take() {
                let _ = recorder.stop();
            }
            return;
        };
        let Some(mut recorder) = self.recorder.take() else {
            return;
        };
        match recorder.stop() {
            Ok(samples) => {
                let seconds = samples.len() as f32 / TARGET_RATE as f32;
                if seconds < 2.0 {
                    self.status = "这段太短，至少 2 秒".to_string();
                } else {
                    self.clips[index] = Some(samples);
                    self.status = "这段已录好".to_string();
                }
            }
            Err(error) => self.status = format!("录制失败：{error}"),
        }
    }

    fn poll_enroll_recorder(&mut self) {
        if self
            .recorder
            .as_ref()
            .is_some_and(local_voice::enroll::Recorder::is_finished)
        {
            self.finish_enroll_recording();
        }
    }

    fn enrollment_clips(&self) -> Option<Vec<Vec<f32>>> {
        let mut clips = Vec::with_capacity(3);
        for clip in &self.clips {
            clips.push(clip.clone()?);
        }
        Some(clips)
    }

    fn recorded_clip_count(&self) -> usize {
        self.clips.iter().filter(|clip| clip.is_some()).count()
    }

    fn start_enrollment(&mut self) {
        if self.enrolling {
            return;
        }
        if self.recording {
            self.status = "请先结束当前听写再生成声纹".to_string();
            return;
        }
        if self.recorder.is_some() {
            self.status = "请先结束声纹录音".to_string();
            return;
        }
        if self.downloading || self.importing || self.verifying {
            self.status = "请先等模型下载、导入或检测完成".to_string();
            return;
        }
        let Some(clips) = self.enrollment_clips() else {
            self.status = "先录 3 段".to_string();
            return;
        };
        if !self.store.is_installed(asset(Role::Vad))
            || !self.store.is_installed(asset(Role::Speaker))
        {
            self.status = "生成声纹需要 VAD 和声纹模型".to_string();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let store =
            Store::with_models_dir(self.home.clone(), self.store.models_dir().to_path_buf());
        let lib_dir = self.lib_dir.clone();
        let output = PathBuf::from(self.settings.voiceprint_path.trim());
        let output = if output.as_os_str().is_empty() {
            self.home.join("voiceprint.json")
        } else {
            output
        };
        self.enrolling = true;
        self.enroll_rx = Some(receiver);
        self.status = "正在生成声纹…".to_string();
        // Reuse a live dictation session when one is already running.
        // Otherwise load only VAD and the speaker model; enrollment does not
        // need ASR, and it must not depend on an existing voiceprint file.
        let session = self
            .session
            .clone()
            .filter(|session| !session.is_finished());

        std::thread::spawn(move || {
            let built = if let Some(session) = session {
                session
                    .build_voiceprint(clips)
                    .map(|voiceprint| (voiceprint.dim, voiceprint.clips, voiceprint))
            } else {
                enroll::build_voiceprint(&store, lib_dir.as_deref(), &clips).map(|result| {
                    (
                        result.voiceprint.dim,
                        result.voiceprint.clips,
                        result.voiceprint,
                    )
                })
            };
            let message = match built {
                Ok((dim, clip_count, voiceprint)) => match voiceprint.save(&output) {
                    Ok(()) => EnrollMsg::Done(output, dim, clip_count),
                    Err(error) => EnrollMsg::Failed(format!("{error:#}")),
                },
                Err(error) => EnrollMsg::Failed(format!("{error:#}")),
            };
            let _ = sender.send(message);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }
}

impl App for VoiceApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.waker = Some(ui.waker());
        self.poll_events();
        self.poll_background();
        self.poll_auto_learn();
        self.poll_field_edit();

        ui.column().fill().children(|ui| {
            ui.row().fill().items_start().children(|ui| {
                ui.column()
                    .w(190)
                    .h_fill()
                    .p(12)
                    .gap(2)
                    .justify_start()
                    .children(|ui| {
                        ui.heading("本地语音输入").text_sm();
                        ui.text("SenseVoice · 全本地").muted();
                        ui.separator();
                        let mut chosen = self.section;
                        for section in Section::ALL {
                            ui.sidebar_item(&mut chosen, section, section.label());
                        }
                        self.section = chosen;
                        ui.spacer();
                        if let Some(version) = &self.sherpa_version {
                            ui.text(format!("sherpa {version}")).muted().text_sm();
                        }
                        if self.ready {
                            ui.badge("就绪").success();
                        } else {
                            ui.badge("未就绪");
                        }
                    });

                ui.column().fill().children(|ui| {
                    ui.row().p(16).gap(10).w_fill().children(|ui| {
                        ui.heading(self.section.label());
                        ui.spacer();
                        if self.recording {
                            ui.badge("正在听").danger();
                        }
                    });
                    ui.separator();
                    ui.scroll()
                        .h_fill()
                        .p(20)
                        .gap(14)
                        .children(|ui| match self.section {
                            Section::Recognition => self.section_recognition(ui),
                            Section::HoldKey => self.section_hold(ui),
                            Section::Dictionary => self.section_dictionary(ui),
                            Section::Snippets => self.section_snippets(ui),
                            Section::Voiceprint => self.section_voiceprint(ui),
                            Section::Models => self.section_models(ui),
                        });
                    ui.separator();
                    self.status_bar(ui);
                });
            });
        });

        self.auto_save();
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        self.stop_live_capture();
        true
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.waker = Some(app.waker());

        if let Some(instance) = &self.instance {
            instance.wake_with(app.waker());
            for activation in instance.activations() {
                app.focus_window_with_token(WINDOW, activation.activation_token());
                self.open_settings(app);
            }
        }

        if !self.tray_tried {
            self.tray_tried = true;
            match Tray::new(APP_ID, &mic_icon(false)) {
                Ok(tray) => {
                    log_line(&self.home, "tray ready");
                    tray.wake_with(app.waker());
                    tray.set_tooltip("本地语音输入");
                    tray.set_menu(&self.menu());
                    self.tray_recording = Some(false);
                    self.tray_paused = Some(false);
                    self.tray_tooltip = Some("本地语音输入".to_string());
                    self.tray = Some(tray);
                }
                Err(error) => {
                    self.status = format!("托盘不可用：{error}");
                    self.open_settings(app);
                }
            }
        }

        self.ensure_hotkey();
        self.poll_uipi();
        self.poll_desktop();
        self.poll_timeout_diag();
        self.poll_external_files();
        self.apply_runtime_settings();
        self.maybe_verify_unmarked();
        self.poll_enroll_recorder();
        self.maybe_idle_unload();

        if let Some(receiver) = &self.hotkey_events {
            let mut held = Vec::new();
            while let Ok(event) = receiver.try_recv() {
                held.push(event);
            }
            let toggling = self.settings.toggle_like();
            for event in held {
                match event {
                    HoldEvent::Down => {
                        if toggling {
                            let running = self
                                .session
                                .as_ref()
                                .map(|session| session.is_recording())
                                .unwrap_or(false);
                            if running {
                                self.release();
                            } else {
                                self.redo_mode = false;
                                self.snippet_mode = false;
                                self.press();
                            }
                        } else {
                            self.redo_mode = false;
                            self.snippet_mode = false;
                            self.press();
                        }
                    }
                    HoldEvent::Up => {
                        if !toggling {
                            self.release();
                        }
                    }
                    HoldEvent::RedoDown => {
                        if toggling {
                            self.status = "重说请用按住说话".to_string();
                        } else {
                            self.press_redo();
                        }
                    }
                    HoldEvent::RedoUp => {
                        if !toggling {
                            self.release();
                        }
                    }
                    HoldEvent::Correct => self.begin_correction(app),
                    HoldEvent::SnippetDown => {
                        if toggling {
                            let running = self
                                .session
                                .as_ref()
                                .map(|session| session.is_recording())
                                .unwrap_or(false);
                            if running {
                                self.release();
                            } else {
                                self.press_snippet();
                            }
                        } else {
                            self.press_snippet();
                        }
                    }
                    HoldEvent::SnippetUp => {
                        if !toggling {
                            self.release();
                        }
                    }
                    HoldEvent::RememberWord => self.apply_word_shortcut(WordAction::Remember),
                    HoldEvent::TempWord => self.apply_word_shortcut(WordAction::Temporary),
                    HoldEvent::ForgetWord => self.apply_word_shortcut(WordAction::Forget),
                    HoldEvent::CorrectLast => self.correct_last_sentence(),
                }
            }
        }

        if self.show_indicator {
            let opacity = indicator::pulse_opacity(self.settings.recording_indicator_opacity());
            if let Some(overlay) = &self.indicator {
                overlay.refresh(opacity);
            } else {
                self.indicator = indicator::Overlay::show(opacity);
                if self.indicator.is_none() {
                    log_line(&self.home, "indicator unavailable");
                }
                self.schedule_indicator_pulse();
            }
        } else if self.indicator.is_some() {
            self.indicator = None;
        }

        let events: Vec<TrayEvent> = self
            .tray
            .as_ref()
            .map(|tray| tray.events().collect())
            .unwrap_or_default();

        for event in events {
            match event {
                TrayEvent::Clicked => self.open_settings(app),
                TrayEvent::Menu(id) if id == MENU_OPEN => self.open_settings(app),
                TrayEvent::Menu(id) if id == MENU_OPEN_HOME => self.open_home_folder(),
                TrayEvent::Menu(id) if id == MENU_CANCEL => self.cancel_dictation(),
                TrayEvent::Menu(id) if id == MENU_MODE => self.switch_trigger_mode(),
                TrayEvent::Menu(id) if id == MENU_PAUSE => self.set_paused(!self.paused),
                TrayEvent::Menu(id) if id == MENU_RESTART_ELEVATED => {
                    self.stop_live_capture();
                    // Let go of the single-instance claim first so the
                    // elevated relaunch can take over.
                    self.instance = None;
                    match insert::restart_elevated() {
                        Ok(()) => {
                            app.quit();
                            return;
                        }
                        Err(error) => self.status = format!("{error}"),
                    }
                }
                TrayEvent::Menu(id) if id == MENU_QUIT => {
                    self.stop_live_capture();
                    app.quit();
                    return;
                }
                _ => {}
            }
        }

        self.sync_tray_menu();
        self.poll_events();
        self.poll_background();

        if self.tray.is_none() && app.windows().is_empty() {
            app.quit();
        }
    }
}

impl VoiceApp {
    fn poll_uipi(&mut self) {
        if self.uipi_checked_at.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.uipi_checked_at = Instant::now();
        if !insert::is_elevated() && insert::foreground_blocks_typing() {
            if !self.uipi_warned {
                self.status =
                    "目标窗口以管理员身份运行，请在托盘菜单选择「以管理员身份重启」".to_string();
                self.uipi_warned = true;
            }
        } else {
            self.uipi_warned = false;
        }
    }

    fn start_key_capture(&mut self, target: CaptureTarget) {
        if self.capturing {
            return;
        }
        self.reset_hotkey();
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        self.capturing = true;
        self.capture_target = target;
        self.capture_rx = Some(receiver);
        self.status = "请按下新的按键…".to_string();
        std::thread::spawn(move || {
            let result = local_voice::hotkey::capture_key(std::time::Duration::from_secs(10))
                .map(|spec| spec.label().to_string())
                .map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    fn poll_user_activity(&mut self) {
        if !local_voice::hotkey::take_user_activity() {
            return;
        }
        if self.live_type_ok && (self.recording || !self.partial.is_empty()) {
            self.live_type_ok = false;
            self.live_draft.reset();
            self.status = "检测到键盘或鼠标操作，停止改写已上屏的草稿".to_string();
        }
    }

    fn flush_stable_draft(&mut self) {
        if !(self.mic_source && self.settings.type_at_cursor && self.live_type_ok) {
            return;
        }
        if let Some(text) = self.live_draft.flush(Instant::now()) {
            self.type_live(&text);
        } else if self.live_draft.pending() {
            self.schedule_stable_flush();
        }
    }

    fn schedule_stable_flush(&self) {
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            std::thread::sleep(local_voice::stability::STABLE_AFTER);
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    fn can_replace_last(&self) -> bool {
        if self.last_typed.is_empty() {
            return false;
        }
        if !insert::target_still_focused(self.type_focus, self.type_control) {
            return false;
        }
        if local_voice::hotkey::take_user_activity() {
            return false;
        }
        let Some(hwnd) = self.last_field else {
            return false;
        };
        local_voice::field::text_still_contains(hwnd, &self.last_typed)
    }

    fn schedule_indicator_pulse(&self) {
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            for _ in 0..1500 {
                std::thread::sleep(Duration::from_millis(80));
                if let Some(waker) = &waker {
                    waker.wake();
                }
            }
        });
    }

    fn cancel_dictation(&mut self) {
        let tailing = self.status.contains("补录尾音");
        if !self.recording && !tailing && !self.discard_result {
            return;
        }
        log_line(&self.home, "cancel capture");
        self.discard_result = true;
        self.bump_type_generation();
        if let Some(session) = &self.session {
            session.cancel();
        }
        self.recording = false;
        self.show_indicator = false;
        self.redo_mode = false;
        self.snippet_mode = false;
        self.live_draft.reset();
        self.partial.clear();
        if self.mic_source && self.settings.type_at_cursor && self.live_type_ok {
            self.enqueue_type(TypeCmd::Live(String::new()));
            self.enqueue_type(TypeCmd::Reset);
        }
        if self.stop_notice.allow("已取消这次听写", true) {
            self.status = "已取消这次听写".to_string();
        }
    }

    fn switch_trigger_mode(&mut self) {
        if self.recording || self.status.contains("补录尾音") {
            self.status = "听写进行中，先结束再切换录音方式".to_string();
            return;
        }
        self.settings.trigger_mode = if self.settings.trigger_mode == "toggle" {
            "hold".to_string()
        } else {
            "toggle".to_string()
        };
        self.mark_settings_dirty();
        self.status = if self.settings.trigger_mode == "toggle" {
            "已改为按一下开关".to_string()
        } else {
            "已改为按住说话".to_string()
        };
    }

    fn apply_word_shortcut(&mut self, action: WordAction) {
        if !self.settings.word_shortcuts {
            return;
        }
        if self.recording || self.capturing {
            self.status = "听写或改键进行中，先选词再按快捷键".to_string();
            return;
        }
        let selected =
            match local_voice::field::confirmed_selected_word(self.settings.selection_clipboard) {
                Ok(term) => term,
                Err(reason) => {
                    self.status = reason.to_string();
                    return;
                }
            };
        let term = selected.trim();
        if !local_voice::words::is_short_word(term) {
            self.status = "请选中一个 2–32 字的短词，不要选整句或路径".to_string();
            return;
        }
        let term = term.to_string();
        let app = local_voice::field::foreground_app();
        match action {
            WordAction::Remember => {
                if self.dictionary.add_term(&term) {
                    self.save_dictionary();
                    self.status = format!("已记住 {term}，下次听写可用");
                } else {
                    self.status = format!("{term} 已在个人词库中");
                }
            }
            WordAction::Temporary => {
                self.temp_words.remember(&app, &term, Instant::now());
                self.status = format!("已临时记住 {term}，当前应用 30 分钟内有效");
            }
            WordAction::Forget => {
                if self.temp_words.forget(&term) {
                    self.status = format!("已去掉临时词 {term}");
                } else if self.dictionary.undo_auto_term(&term) {
                    self.save_dictionary();
                    self.status = format!("已撤销自动学到的 {term}");
                } else if self.dictionary.shortcut_removable(&term) && self.dictionary.remove(&term)
                {
                    self.save_dictionary();
                    self.status = format!("已从个人词库移除 {term}");
                } else {
                    self.status = format!("没有可撤销的 {term}");
                }
            }
        }
    }

    fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        if paused {
            if self.recording {
                self.release();
            }
            self.reset_hotkey();
            self.status = "听写已暂停".to_string();
        } else {
            self.status = "听写已恢复".to_string();
        }
    }

    fn begin_correction(&mut self, app: &mut AppControl<'_>) {
        let snapshot = local_voice::field::snapshot_focus();
        let selected =
            local_voice::field::selected_text_with_clipboard(self.settings.selection_clipboard);
        let Some(original) = selected.filter(|text| !text.trim().is_empty()) else {
            self.status = "先选中要纠正的词，再按纠错键".to_string();
            return;
        };
        let nearby = snapshot
            .as_ref()
            .filter(|item| item.native)
            .map(|item| item.nearby())
            .unwrap_or_default();
        self.correction_suggestions = self.dictionary.suggest(&original, &nearby, 5);
        self.last = original.clone();
        self.corrected = original.clone();
        self.corrected_mirror = original.clone();
        self.corrected_dirty = false;
        self.correction = snapshot.map(|snapshot| CorrectionTarget {
            hwnd: snapshot.hwnd,
            start: snapshot.sel_start,
            end: snapshot.sel_end,
            native: snapshot.native,
            original: original.clone(),
        });
        if self.correction.is_none() {
            self.correction = Some(CorrectionTarget {
                hwnd: 0,
                start: 0,
                end: 0,
                native: false,
                original,
            });
        }
        self.section = Section::Dictionary;
        self.open_settings(app);
        self.status = "改好选中的词后，可只改这次或记住纠错".to_string();
    }

    fn correct_last_sentence(&mut self) {
        if !self.settings.correction_shortcut || !self.dictionary.auto_learn {
            return;
        }
        if self.recording || self.capturing {
            self.status = "听写或改键进行中，先结束再纠正上一句".to_string();
            return;
        }
        if self
            .post_final_until
            .is_none_or(|until| Instant::now() >= until)
        {
            self.post_final_hint = None;
            self.post_final_until = None;
            self.status = "上一句纠正已过期".to_string();
            return;
        }
        let Some((wrong, right)) = self.post_final_hint.clone() else {
            self.status = "上一句没有可纠正的候选".to_string();
            return;
        };
        let Some(hwnd) = self.last_field else {
            self.status = "上一句不在可核对的原生输入框里".to_string();
            return;
        };
        let Some(snapshot) = local_voice::field::snapshot_hwnd(hwnd).filter(|item| item.native)
        else {
            self.status = "原文读不到，未纠正上一句".to_string();
            return;
        };
        let expected = self
            .type_native
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .filter(|(known, _)| *known == hwnd)
            .map(|(_, text)| text.clone());
        if expected.as_deref() != Some(snapshot.text.as_str()) {
            self.status = "原文已改动，未纠正上一句".to_string();
            return;
        }
        if snapshot.text.matches(&self.last_typed).count() != 1
            || self.last_typed.matches(&wrong).count() != 1
        {
            self.status = "上一句对不上，未纠正".to_string();
            return;
        }
        let Some(at) = snapshot.text.find(&self.last_typed) else {
            self.status = "上一句对不上，未纠正".to_string();
            return;
        };
        let Some(inner) = self.last_typed.find(&wrong) else {
            self.status = "上一句对不上，未纠正".to_string();
            return;
        };
        let start = snapshot.text[..at + inner].encode_utf16().count();
        let end = start + wrong.encode_utf16().count();
        match local_voice::field::replace_native_selection(hwnd, start, end, &right) {
            Ok(()) => {
                self.last_typed = self.last_typed.replacen(&wrong, &right, 1);
                if let Some((_, text)) = self
                    .type_native
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .as_mut()
                {
                    *text = snapshot.text.replacen(&wrong, &right, 1);
                }
                self.post_final_hint = None;
                self.post_final_until = None;
                self.status = format!("已把上一句的「{wrong}」改成 {right}");
            }
            Err(error) => self.status = format!("纠正上一句失败：{error}"),
        }
    }

    fn schedule_field_watch(&self) {
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            for _ in 0..70 {
                std::thread::sleep(Duration::from_millis(200));
                if let Some(waker) = &waker {
                    waker.wake();
                }
            }
        });
    }

    fn poll_timeout_diag(&mut self) {
        if let Some(line) = local_voice::field::take_timeout_diag() {
            log_line(&self.home, &line);
        }
    }

    fn poll_desktop(&mut self) {
        if self.recording && !local_voice::field::input_desktop_available() {
            self.cancel_dictation();
            self.status = "桌面已切换，已结束这次听写".to_string();
        }
    }

    fn poll_recent_scope(&mut self) {
        let app = local_voice::field::foreground_app();
        if !self.learning_allowed(&app) {
            self.recent_said.clear();
        }
    }

    fn field_composing(hwnd: isize) -> bool {
        local_voice::field::ime_composing(hwnd).unwrap_or(true)
    }

    fn poll_field_edit(&mut self) {
        if let Some((armed_at, hwnd, spoken)) = self.watch_arm.clone() {
            if Self::field_composing(hwnd) {
                return;
            }
            if armed_at.elapsed() >= FIELD_SETTLE {
                self.watch_arm = None;
                if let Some(before) = local_voice::field::native_text(hwnd) {
                    if let Some(print) = local_voice::field::SpanPrint::capture(&before, &spoken) {
                        self.field_watch = Some(FieldWatch {
                            until: Instant::now() + FIELD_WATCH,
                            hwnd,
                            before,
                            spoken,
                            print,
                            stable: local_voice::field::StableEdit::default(),
                        });
                    }
                }
            }
        }
        let Some(watch) = self.field_watch.as_mut() else {
            return;
        };
        if Instant::now() >= watch.until {
            self.field_watch = None;
            return;
        }
        if Self::field_composing(watch.hwnd) {
            watch.stable = local_voice::field::StableEdit::default();
            return;
        }
        let Some(after) = local_voice::field::native_text(watch.hwnd) else {
            self.field_watch = None;
            return;
        };
        if !watch.stable.ready(&watch.before, &after, Instant::now()) {
            return;
        }
        let spoken = watch.spoken.clone();
        let Some(edited) = watch.print.extract(&after) else {
            watch.stable = local_voice::field::StableEdit::default();
            return;
        };
        self.field_watch = None;
        let app = local_voice::field::foreground_app();
        if !self.learning_allowed(&app) {
            return;
        }
        let outcome = self
            .dictionary
            .learn_hotword_evidence_in(&spoken, &edited, &app);
        self.record_eval_cases(&outcome);
        if !outcome.applied.is_empty() || !outcome.pending.is_empty() || !outcome.undone.is_empty()
        {
            self.save_dictionary();
        }
        if !outcome.undone.is_empty() {
            self.status = format!("已撤销 {}", summarize_changes(&outcome.undone));
        } else if !outcome.applied.is_empty() {
            self.status = format!("已确认并生效 {}", summarize_changes(&outcome.applied));
        } else {
            self.status = "已记下这次改字的热词证据".to_string();
        }
    }

    fn bump_type_generation(&self) {
        self.type_generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn refresh_file_stamps(&mut self) {
        self.settings_stamp = file_stamp(&settings_path(&self.home));
        self.dictionary_stamp = file_stamp(&Dictionary::path_in(&self.home));
        self.snippets_stamp = file_stamp(&local_voice::snippets::SnippetBook::path_in(&self.home));
        self.literals_stamp = file_stamp(&local_voice::literal::LiteralBook::path_in(&self.home));
    }

    fn poll_external_files(&mut self) {
        if self.recording || self.recorder.is_some() {
            return;
        }
        let settings_path = settings_path(&self.home);
        let settings_stamp = file_stamp(&settings_path);
        if self.saved && settings_stamp != self.settings_stamp {
            let (settings, problem) = Settings::load_reporting(&settings_path);
            self.settings = settings;
            self.settings.clamp();
            self.settings_stamp = settings_stamp;
            self.reset_hotkey();
            if let Some(problem) = problem {
                self.status = problem;
            } else {
                self.status = "已重新载入设置".to_string();
            }
        }
        let dictionary_path = Dictionary::path_in(&self.home);
        let dictionary_stamp = file_stamp(&dictionary_path);
        if dictionary_stamp != self.dictionary_stamp {
            let (dictionary, problem) = Dictionary::load_reporting(&dictionary_path);
            self.dictionary = dictionary;
            self.rebuild_dictionary_rows();
            if let Some(session) = &self.session {
                session.set_dictionary(self.dictionary.clone());
            }
            self.dictionary_stamp = dictionary_stamp;
            if let Some(problem) = problem {
                self.status = problem;
            }
        }
        let snippets_path = local_voice::snippets::SnippetBook::path_in(&self.home);
        let snippets_stamp = file_stamp(&snippets_path);
        if snippets_stamp != self.snippets_stamp {
            self.snippets = local_voice::snippets::SnippetBook::load(&snippets_path);
            self.snippets_stamp = snippets_stamp;
        }
        let literals_path = local_voice::literal::LiteralBook::path_in(&self.home);
        let literals_stamp = file_stamp(&literals_path);
        if literals_stamp != self.literals_stamp {
            self.literals = local_voice::literal::LiteralBook::load(&literals_path);
            self.literals_stamp = literals_stamp;
            if let Some(session) = &self.session {
                session.set_polish(self.polish_options());
            }
        }
    }

    fn polish_options(&self) -> local_voice::rewrite::PolishOptions {
        let mut options = local_voice::rewrite::PolishOptions::from_settings(&self.settings);
        options.literals = self.literals.pairs();
        options
    }

    fn save_literals(&mut self) {
        if let Err(error) = self
            .literals
            .save(&local_voice::literal::LiteralBook::path_in(&self.home))
        {
            self.status = format!("文本替换保存失败：{error}");
        } else {
            self.literals_stamp =
                file_stamp(&local_voice::literal::LiteralBook::path_in(&self.home));
            if let Some(session) = &self.session {
                session.set_polish(self.polish_options());
            }
        }
    }

    fn save_snippets(&mut self) {
        if let Err(error) = self
            .snippets
            .save(&local_voice::snippets::SnippetBook::path_in(&self.home))
        {
            self.status = format!("模板保存失败：{error}");
        } else {
            self.snippets_stamp =
                file_stamp(&local_voice::snippets::SnippetBook::path_in(&self.home));
        }
    }

    fn type_live(&mut self, text: &str) {
        if insert::foreground_blocks_typing() {
            self.live_type_ok = false;
            return;
        }
        if !insert::target_still_focused(self.type_focus, self.type_control) {
            self.live_type_ok = false;
            self.status = if self.type_focus == 0 || self.type_control == 0 {
                "焦点读不到，停止上屏".to_string()
            } else {
                "焦点已离开，停止改写已上屏的草稿".to_string()
            };
            return;
        }
        if let Some(reason) = local_voice::field::write_block(self.type_control) {
            self.live_type_ok = false;
            self.status = reason.to_string();
            return;
        }
        if let Err(reason) = native_watch_ok(&self.type_native, self.type_control) {
            self.live_type_ok = false;
            self.status = reason.to_string();
            return;
        }
        self.enqueue_type(TypeCmd::Live(text.to_string()));
    }

    fn enqueue_type(&mut self, command: TypeCmd) {
        if self.type_tx.is_none() {
            let (text_tx, text_rx) = mpsc::channel::<TypeJob>();
            let (result_tx, result_rx) = mpsc::channel();
            let waker = self.waker.clone();
            let target = Arc::clone(&self.type_target);
            let native = Arc::clone(&self.type_native);
            let generation = Arc::clone(&self.type_generation);
            std::thread::spawn(move || {
                let mut typed = String::new();
                while let Ok(job) = text_rx.recv() {
                    if job.generation != generation.load(std::sync::atomic::Ordering::Relaxed) {
                        let _ = result_tx.send(Ok(()));
                        continue;
                    }
                    let result = match job.command {
                        TypeCmd::Reset => {
                            typed.clear();
                            Ok(())
                        }
                        TypeCmd::Live(text) => {
                            let previous = typed.clone();
                            let outcome =
                                type_if_focused(&target, &native, &previous, &text, || {
                                    insert::replace_typed(&previous, &text)
                                })
                                .map_err(|error| format!("{error:#}"));
                            if outcome.is_ok() {
                                typed = text;
                            }
                            outcome
                        }
                        TypeCmd::Commit(text) => {
                            let previous = typed.clone();
                            let outcome =
                                type_if_focused(&target, &native, &previous, &text, || {
                                    insert::replace_typed(&previous, &text)
                                })
                                .map_err(|error| format!("{error:#}"));
                            typed.clear();
                            outcome
                        }
                        TypeCmd::Replace { previous, next } => {
                            let outcome =
                                type_if_focused(&target, &native, &previous, &next, || {
                                    insert::replace_typed(&previous, &next)
                                })
                                .map_err(|error| format!("{error:#}"));
                            typed.clear();
                            outcome
                        }
                    };
                    let _ = result_tx.send(result);
                    if let Some(waker) = &waker {
                        waker.wake();
                    }
                }
            });
            self.type_tx = Some(text_tx);
            self.type_rx = Some(result_rx);
        }
        if let Some(sender) = &self.type_tx {
            let job = TypeJob {
                generation: self
                    .type_generation
                    .load(std::sync::atomic::Ordering::Relaxed),
                command,
            };
            if sender.send(job).is_err() {
                self.type_tx = None;
                self.type_rx = None;
                self.status = "无法输入到光标：输入线程已退出".to_string();
            }
        }
    }

    fn maybe_verify_unmarked(&mut self) {
        if self.auto_verified
            || self.verifying
            || self.downloading
            || self.importing
            || self.waker.is_none()
        {
            return;
        }
        self.auto_verified = true;
        if self.store.needs_verify() {
            self.verify_models();
        }
    }

    fn verify_models(&mut self) {
        if self.verifying {
            return;
        }
        if self.downloading || self.importing {
            self.status = "请先等模型下载或导入完成".to_string();
            return;
        }
        let store = self.store.clone();
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        self.verifying = true;
        self.verify_rx = Some(receiver);
        self.status = "正在检测模型…".to_string();
        std::thread::spawn(move || {
            let result = store.verify().map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    fn apply_verify_result(&mut self, result: Result<Vec<(String, bool)>, String>) {
        self.verifying = false;
        self.verify_rx = None;
        match result {
            Ok(results) => {
                let need_speaker = self.settings.use_voiceprint;
                let bad: Vec<String> = results
                    .iter()
                    .filter(|(file, ok)| {
                        !ok && Store::required_for_dictation(
                            need_speaker,
                            self.settings.streaming(),
                        )
                        .any(|asset| asset.file == file)
                    })
                    .map(|(file, _)| file.clone())
                    .collect();
                let speaker_missing = results.iter().any(|(file, ok)| {
                    !ok && file
                        == local_voice::models::asset(local_voice::models::Role::Speaker).file
                });
                if bad.is_empty() {
                    self.model_problem = None;
                    self.status = if speaker_missing {
                        "听写模型检测通过；声纹模型仍需导入".to_string()
                    } else {
                        "模型检测通过".to_string()
                    };
                } else {
                    self.model_problem = Some(format!("模型不完整或校验失败：{}", bad.join("，")));
                    self.status = "模型检测失败".to_string();
                }
            }
            Err(error) => {
                self.model_problem = Some(format!("模型检测失败：{error}"));
                self.status = "模型检测失败".to_string();
            }
        }
        self.refresh_models();
    }
    fn stop_live_capture(&mut self) {
        if self.recording {
            self.release();
        }
        if let Some(mut recorder) = self.recorder.take() {
            let _ = recorder.stop();
        }
        self.enroll_slot = None;
    }

    fn auto_save(&mut self) {
        if self.saved {
            return;
        }
        self.settings.clamp();
        match self.settings.save(&settings_path(&self.home)) {
            Ok(()) => {
                self.saved = true;
                self.settings_stamp = file_stamp(&settings_path(&self.home));
                self.apply_runtime_settings();
            }
            Err(error) => {
                self.status = format!("设置保存失败：{error}");
            }
        }
    }

    fn apply_runtime_settings(&mut self) {
        if self.recording
            || self.recorder.is_some()
            || self.verifying
            || self.downloading
            || self.importing
            || self.enrolling
        {
            return;
        }
        let models = self.settings.models_path(&self.home);
        if models != self.store.models_dir() {
            self.store = Store::with_models_dir(self.home.clone(), models);
            self.refresh_models();
            self.auto_verified = false;
            self.reset_session();
        }
        self.check_session_signature();
        if let Some(session) = &self.session {
            session.set_polish(self.polish_options());
        }
        local_voice::hotkey::set_word_shortcuts(self.settings.word_shortcuts);
        local_voice::hotkey::set_correction_shortcut(self.settings.correction_shortcut);
        self.temp_words.expire(Instant::now());
    }
}

/// Append one recognized sentence to a history buffer, keeping it within
/// `MAX_HISTORY_CHARS` so the learning diff and the UI stay fast.
fn append_history(buffer: &mut String, text: &str) {
    if buffer.is_empty() {
        *buffer = text.to_string();
    } else {
        buffer.push('\n');
        buffer.push_str(text);
    }
    truncate_history(buffer);
}

fn truncate_history(buffer: &mut String) {
    let count = buffer.chars().count();
    if count <= MAX_HISTORY_CHARS {
        return;
    }
    let mut trimmed: String = buffer.chars().skip(count - MAX_HISTORY_CHARS).collect();
    // Restart at the next line so the tail does not begin mid-sentence.
    if let Some(position) = trimmed.find('\n') {
        trimmed = trimmed[position + 1..].to_string();
    }
    *buffer = trimmed;
}

fn summarize_changes(changes: &[Change]) -> String {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    for change in changes {
        let key = (change.from.as_str(), change.to.as_str());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        parts.push(format!("{}→{}", change.from, change.to));
    }
    parts.join("，")
}

fn log_line(home: &std::path::Path, message: &str) {
    use std::io::Write;
    use std::sync::Mutex;

    const MAX_LOG_BYTES: u64 = 512 * 1024;
    static LOG: Mutex<Option<(PathBuf, std::fs::File, u64)>> = Mutex::new(None);

    let path = home.join("app.log");
    let mut slot = LOG.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let line = format!("[{}] {message}\n", timestamp());
    let oversized = slot
        .as_ref()
        .map(|(_, _, written)| *written > MAX_LOG_BYTES)
        .unwrap_or(false);
    let needs_open = oversized
        || slot
            .as_ref()
            .map(|(cached, _, _)| cached != &path)
            .unwrap_or(true);
    if needs_open {
        *slot = None;
        let mut existing = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        if oversized || existing > MAX_LOG_BYTES {
            let _ = std::fs::rename(&path, home.join("app.log.1"));
            existing = 0;
        }
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            Ok(file) => *slot = Some((path.clone(), file, existing)),
            Err(_) => return,
        }
    }
    if let Some((_, file, written)) = slot.as_mut() {
        if file.write_all(line.as_bytes()).is_ok() {
            *written += line.len() as u64;
        }
    }
}

fn timestamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}", now.as_secs())
}

fn default_import_dir() -> String {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return String::new();
    };
    let path = PathBuf::from(appdata).join("Cindy").join("voice-models");
    if path.is_dir() {
        path.display().to_string()
    } else {
        String::new()
    }
}

fn mic_icon(listening: bool) -> Bitmap {
    const GLYPH: &[u8] = include_bytes!("assets/mic-icon.png");
    let source = Bitmap::from_png(GLYPH).expect("mic icon png");
    let (width, height) = source.size();
    let (red, green, blue) = if listening {
        (176, 24, 40)
    } else {
        (122, 14, 28)
    };
    let mut rgba = source.rgba().to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        if pixel[3] == 0 {
            pixel[0] = 0;
            pixel[1] = 0;
            pixel[2] = 0;
            continue;
        }
        pixel[0] = red;
        pixel[1] = green;
        pixel[2] = blue;
    }
    Bitmap::from_rgba(width, height, rgba).expect("mic icon rgba")
}

fn type_if_focused(
    target: &Arc<(
        std::sync::atomic::AtomicIsize,
        std::sync::atomic::AtomicIsize,
    )>,
    native: &Arc<Mutex<Option<(isize, String)>>>,
    previous: &str,
    next: &str,
    write: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let window = target.0.load(std::sync::atomic::Ordering::Relaxed);
    let control = target.1.load(std::sync::atomic::Ordering::Relaxed);
    if !insert::target_still_focused(window, control) {
        anyhow::bail!("焦点已离开或读不到，已停止上屏");
    }
    if let Some(reason) = local_voice::field::write_block(control) {
        anyhow::bail!("{reason}");
    }
    native_watch_ok(native, control).map_err(|reason| anyhow::anyhow!("{reason}"))?;
    let expected = native_expected_after(native, control, previous, next)?;
    write()?;
    if !insert::target_still_focused(window, control) {
        anyhow::bail!("焦点已离开或读不到，已停止上屏");
    }
    if let Some((expected, caret)) = expected {
        local_voice::field::verify_native_write(control, &expected, caret)
            .map_err(|reason| anyhow::anyhow!("{reason}"))?;
        let mut guard = native
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((hwnd, current)) = guard.as_mut() {
            if *hwnd == control {
                *current = expected;
            }
        }
    } else {
        refresh_native_watch(native, control);
    }
    Ok(())
}

fn native_expected_after(
    native: &Arc<Mutex<Option<(isize, String)>>>,
    control: isize,
    previous: &str,
    next: &str,
) -> anyhow::Result<Option<(String, usize)>> {
    let watching = native
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .is_some_and(|(hwnd, _)| *hwnd == control);
    if !watching {
        return Ok(None);
    }
    let Some(snapshot) = local_voice::field::snapshot_focus()
        .filter(|snapshot| snapshot.native && snapshot.hwnd == control)
    else {
        anyhow::bail!("原文读不到，已停止上屏");
    };
    let expected =
        local_voice::field::expected_after_typed(&snapshot.text, snapshot.sel_end, previous, next)
            .ok_or_else(|| anyhow::anyhow!("原文已改动，已停止上屏"))?;
    let caret = local_voice::field::expected_caret_after_typed(
        &snapshot.text,
        snapshot.sel_end,
        previous,
        next,
    )
    .ok_or_else(|| anyhow::anyhow!("原文已改动，已停止上屏"))?;
    Ok(Some((expected, caret)))
}

fn native_watch_ok(
    native: &Arc<Mutex<Option<(isize, String)>>>,
    control: isize,
) -> Result<(), &'static str> {
    let guard = native
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some((hwnd, expected)) = guard.as_ref() else {
        return Ok(());
    };
    if *hwnd != control {
        return Ok(());
    }
    local_voice::field::native_document_matches(
        expected,
        local_voice::field::native_text(control).as_deref(),
    )
}

fn refresh_native_watch(native: &Arc<Mutex<Option<(isize, String)>>>, control: isize) {
    let mut guard = native
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some((hwnd, expected)) = guard.as_mut() else {
        return;
    };
    if *hwnd != control {
        return;
    }
    if let Some(text) = local_voice::field::native_text(control) {
        *expected = text;
    }
}

fn main() -> Result<(), cpui::Error> {
    // Typing into an administrator window (an elevated terminal, an admin
    // IDE, ...) needs the same integrity level: Windows silently drops input
    // injected from a lower one. Relaunch through the UAC prompt when
    // possible; if the user declines, keep running unelevated (typing into
    // elevated windows shows a hint, and the tray menu offers a retry).
    if !insert::is_elevated() && insert::restart_elevated().is_ok() {
        return Ok(());
    }
    let instance = match SingleInstance::acquire(APP_ID) {
        Ok(Acquired::Held(instance)) => Some(instance),
        Ok(Acquired::Forwarded) => return Ok(()),
        Err(_) => None,
    };
    let home = Store::resolve(None)
        .map(|store| store.home().to_path_buf())
        .unwrap_or_else(|_| PathBuf::from("."));
    let app = VoiceApp::new(home, instance);
    cpui::run_in_background(
        Options::new("本地语音输入")
            .app_id(APP_ID)
            .icon(mic_icon(false)),
        app,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui_test::{Harness, Role, Setup};

    fn temp_home(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("local-voice-ui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn harness(tag: &str) -> Harness<VoiceApp> {
        Harness::with(
            Setup::new().size(920, 700),
            VoiceApp::new(temp_home(tag), None),
        )
    }

    #[test]
    fn tray_and_app_icon_is_ringless_black_red_and_doubled() {
        let idle = mic_icon(false);
        let listening = mic_icon(true);
        assert_eq!(idle.size(), (82, 82));
        assert_eq!(listening.size(), (82, 82));
        let rgba = idle.rgba();
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        let center = ((41 * 82 + 41) * 4) as usize;
        assert!(rgba[center + 3] > 200, "microphone body should stay opaque");
        assert_eq!(&rgba[center..center + 3], &[122, 14, 28]);
        let outside = ((4 * 82 + 4) * 4) as usize;
        assert_eq!(rgba[outside + 3], 0, "circular border should be gone");
        let live = listening.rgba();
        assert_eq!(&live[center..center + 3], &[176, 24, 40]);
    }

    #[test]
    fn sidebar_and_default_section_render() {
        let harness = harness("nav");
        for section in Section::ALL {
            assert!(
                harness.find(Role::Link, section.label()).is_some(),
                "missing nav item {}",
                section.label()
            );
        }
        assert!(harness.find(Role::Switch, "启用 VAD").is_some());
    }

    #[test]
    fn sections_are_six_without_test_or_about() {
        let harness = harness("nav2");
        for label in ["识别", "按键设置", "个人词库", "语音模板", "声纹", "模型"]
        {
            assert!(harness.find(Role::Link, label).is_some(), "missing {label}");
        }
        assert!(harness.find(Role::Link, "测试").is_none());
        assert!(harness.find(Role::Link, "关于").is_none());
        assert!(harness.find(Role::Label, "识别结果").is_none());
    }

    #[test]
    fn models_show_error_state_and_verify_detail() {
        let mut harness = harness("modelstate");
        harness.app.section = Section::Models;
        harness.frame();
        let missing = harness
            .all(Role::Label)
            .iter()
            .filter(|element| element.name() == Some("缺失"))
            .count();
        assert!(missing >= 1, "expected at least one missing badge");
        harness.app.verify_models();
        for _ in 0..80 {
            harness.frame();
            if !harness.app.verifying {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(harness
            .app
            .model_problem
            .as_deref()
            .unwrap_or("")
            .contains("模型不完整"));
    }

    #[test]
    fn models_offer_a_verify_button() {
        let mut harness = harness("verify");
        harness.app.section = Section::Models;
        harness.frame();
        assert!(harness.find(Role::Button, "检测模型").is_some());
    }

    #[test]
    fn dictation_is_key_only_and_no_microphone_nav() {
        let harness = harness("controls");
        assert!(harness.find(Role::Button, "开始听写").is_none());
        assert!(harness.find(Role::Link, "麦克风").is_none());
    }

    #[test]
    fn dictionary_lists_terms_with_comma_separated_variants() {
        let home = temp_home("commas");
        let mut harness = Harness::with(
            Setup::new().size(920, 700),
            VoiceApp::new(home.clone(), None),
        );
        harness.app.dictionary.add_variant("JSON", "杰森");
        harness.app.dictionary.add_variant("JSON", "杰生");
        harness.app.rebuild_dictionary_rows();
        harness.app.section = Section::Dictionary;
        harness.frame();
        assert!(harness.find(Role::Label, "杰森，杰生").is_some());
    }

    #[test]
    fn voiceprint_shows_the_reading_passages() {
        let mut harness = harness("passages");
        harness.app.section = Section::Voiceprint;
        harness.frame();
        assert!(harness.find(Role::Label, PASSAGES[0]).is_some());
        assert!(harness.find(Role::Label, "第 1 / 3 段").is_some());
    }

    #[test]
    fn settings_persist_without_pressing_save() {
        let home = temp_home("autosave");
        let mut harness = Harness::with(
            Setup::new().size(920, 700),
            VoiceApp::new(home.clone(), None),
        );
        harness.app.settings.threads = 3;
        harness.app.saved = false;
        harness.frame();
        let text = std::fs::read_to_string(settings_path(&home)).unwrap_or_default();
        assert!(text.contains("\"threads\": 3"));
    }

    #[test]
    fn sidebar_sits_at_the_top_of_the_window() {
        let harness = harness("align");
        let link = harness.find(Role::Link, "识别").expect("navigation item");
        let rect = link.rect();
        assert!(rect.y < 80.0, "sidebar starts too low: y={}", rect.y);
        assert!(rect.x < 200.0, "sidebar is not on the left: x={}", rect.x);
    }

    #[test]
    fn switching_section_shows_dictionary() {
        let mut harness = harness("switch");
        harness.app.section = Section::Dictionary;
        harness.frame();
        assert!(harness.find(Role::Button, "添加").is_some());
        assert!(harness.find(Role::Switch, "启用纠偏").is_some());
    }

    #[test]
    fn voiceprint_section_explains_enrollment() {
        let mut harness = harness("voiceprint");
        harness.app.section = Section::Voiceprint;
        harness.frame();
        assert!(harness.find(Role::Button, "生成并保存声纹").is_some());
        let record_buttons = harness
            .all(Role::Button)
            .iter()
            .filter(|element| element.name() == Some("开始朗读"))
            .count();
        assert_eq!(record_buttons, 3);
    }

    #[test]
    fn models_section_offers_download() {
        let mut harness = harness("models");
        harness.app.section = Section::Models;
        harness.frame();
        assert!(harness.find(Role::Button, "下载缺失模型").is_some());
        assert!(harness.find(Role::Button, "从目录导入").is_some());
        assert!(harness.find(Role::TextInput, "模型目录").is_some());
        assert!(harness.find(Role::TextInput, "导入目录").is_some());
    }

    #[test]
    fn trigger_mode_and_cursor_output_are_configured() {
        let home = temp_home("trigger");
        let mut harness = Harness::with(
            Setup::new().size(920, 700),
            VoiceApp::new(home.clone(), None),
        );
        harness.app.section = Section::HoldKey;
        harness.frame();
        assert!(harness.find(Role::Switch, "按键触发听写").is_some());
        assert!(harness.find(Role::Switch, "输入到光标位置").is_some());
        assert!(harness.find(Role::Switch, "按停顿切段").is_some());
        harness.app.settings.trigger_mode = "toggle".to_string();
        harness.app.saved = false;
        harness.frame();
        let text = std::fs::read_to_string(settings_path(&home)).unwrap_or_default();
        assert!(text.contains("\"trigger_mode\": \"toggle\""));
        assert!(text.contains("\"type_at_cursor\": true"));
    }

    #[test]
    fn saving_writes_settings_json() {
        let home = temp_home("save");
        let mut harness = Harness::with(
            Setup::new().size(920, 700),
            VoiceApp::new(home.clone(), None),
        );
        harness.app.settings.models_dir = home.join("custom-models").display().to_string();
        harness.app.saved = false;
        harness.frame();
        let text = std::fs::read_to_string(settings_path(&home)).unwrap_or_default();
        assert!(text.contains("hold_key"));
        assert!(text.contains("custom-models"));
    }

    #[test]
    fn voiceprint_switch_persists_without_pressing_save() {
        let home = temp_home("voiceprint-save");
        let mut harness = Harness::with(
            Setup::new().size(920, 700),
            VoiceApp::new(home.clone(), None),
        );
        harness.app.section = Section::Voiceprint;
        harness.frame();
        harness.click(Role::Switch, "启用声纹门控");
        harness.frame();
        let text = std::fs::read_to_string(settings_path(&home)).unwrap_or_default();
        assert!(
            text.contains("\"use_voiceprint\": true"),
            "voiceprint switch was not saved: {text}"
        );
    }

    #[test]
    fn recognition_page_shows_device_and_preview_controls() {
        let mut harness = harness("recog-controls");
        assert!(harness.find(Role::Switch, "显示实时草稿").is_some());
        assert_eq!(harness.app.settings.asr_mode, "streaming");
        harness.app.settings.asr_mode = "offline".to_string();
        harness.app.saved = false;
        harness.frame();
        let text = std::fs::read_to_string(settings_path(&harness.app.home)).unwrap_or_default();
        assert!(text.contains("\"asr_mode\": \"offline\""));
        assert!(harness.find(Role::Button, "刷新设备").is_some());
        assert!(harness.find(Role::Button, "保存设置").is_none());
    }

    #[test]
    fn adding_a_dictionary_term_persists_it() {
        let home = temp_home("dict");
        let mut harness = Harness::with(
            Setup::new().size(920, 700),
            VoiceApp::new(home.clone(), None),
        );
        harness.app.section = Section::Dictionary;
        harness.frame();
        assert!(harness.find(Role::Switch, "启用选词快捷键").is_some());
        harness.app.new_term = "JSON".to_string();
        harness.app.new_variant = "杰森，jason".to_string();
        harness.click(Role::Button, "添加");
        let saved = Dictionary::load(&Dictionary::path_in(&home));
        assert_eq!(saved.entries.len(), 1);
        assert_eq!(saved.entries[0].term, "JSON");
        assert_eq!(saved.entries[0].variants, vec!["杰森", "jason"]);
    }
}
