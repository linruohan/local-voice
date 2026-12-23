#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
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

mod session;
mod tray;
mod view;

const APP_ID: &str = "dev.cindy.LocalVoice";
const WINDOW: Window = Window::MAIN;
fn indicator_window() -> Window {
    Window::named("indicator")
}

const PASSAGES: [&str; 3] = [
    "今天上午我先整理一下这周的工作安排，下午再把需要讨论的问题列出来，发给大家提前看看。",
    "如果明天的天气不错，我们可以早点出发，路上顺便买些水果和零食，中午就在公园里吃饭。",
    "请帮我把这段内容改得更简洁一些，保留关键数字和结论，然后用三到五句话总结一下重点。",
];
const MENU_OPEN: &str = "open";
const MENU_QUIT: &str = "quit";
const MENU_RESTART_ELEVATED: &str = "restart-elevated";
/// Keep only the most recent characters of the recognition history, so the
/// learning diff and the UI stay fast during long sessions.
const MAX_HISTORY_CHARS: usize = 4_000;
/// After this much silence following a manual edit, auto-learn writes the
/// difference into the dictionary without needing the button.
const AUTO_LEARN_DELAY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Recognition,
    HoldKey,
    Dictionary,
    Voiceprint,
    Models,
}

impl Section {
    const ALL: [Section; 5] = [
        Section::Recognition,
        Section::HoldKey,
        Section::Dictionary,
        Section::Voiceprint,
        Section::Models,
    ];

    fn label(&self) -> &'static str {
        match self {
            Section::Recognition => "识别",
            Section::HoldKey => "按键设置",
            Section::Dictionary => "个人词库",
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
    type_tx: Option<mpsc::Sender<String>>,
    type_rx: Option<Receiver<Result<(), String>>>,
    instance: Option<SingleInstance>,
    tray: Option<Tray>,
    tray_tried: bool,
    tray_recording: Option<bool>,
    session: Option<Arc<Session>>,
    receiver: Option<Receiver<Event>>,
    waker: Option<Waker>,
    hotkey: Option<HoldListener>,
    hotkey_events: Option<Receiver<HoldEvent>>,
    hotkey_name: Option<String>,
    hotkey_retry_at: Option<Instant>,
    recording: bool,
    capturing: bool,
    capture_rx: Option<Receiver<std::result::Result<String, String>>>,
    model_problem: Option<String>,
    show_indicator: bool,
    indicator_open: bool,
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
}

impl VoiceApp {
    fn new(home: PathBuf, instance: Option<SingleInstance>) -> Self {
        let (settings, settings_problem) = Settings::load_reporting(&settings_path(&home));
        let store = Store::with_models_dir(home.clone(), settings.models_path(&home));
        let (dictionary, dictionary_problem) =
            Dictionary::load_reporting(&Dictionary::path_in(&home));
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
            instance,
            tray: None,
            tray_tried: false,
            tray_recording: None,
            session: None,
            receiver: None,
            waker: None,
            hotkey: None,
            hotkey_events: None,
            hotkey_name: None,
            hotkey_retry_at: None,
            recording: false,
            capturing: false,
            capture_rx: None,
            model_problem: None,
            show_indicator: false,
            indicator_open: false,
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
        };
        app.rebuild_device_options();
        app.rebuild_dictionary_rows();
        app.settings.clamp();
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
        let need_speaker = self.settings.use_voiceprint;
        let speaker = asset(Role::Speaker).file;
        self.models
            .iter()
            .filter(|(file, installed, present)| {
                !*installed && !*present && (need_speaker || *file != speaker)
            })
            .count()
    }

    fn unverified_models(&self) -> usize {
        let need_speaker = self.settings.use_voiceprint;
        let speaker = asset(Role::Speaker).file;
        self.models
            .iter()
            .filter(|(file, installed, present)| {
                !*installed && *present && (need_speaker || *file != speaker)
            })
            .count()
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
                let variants = if entry.variants.is_empty() {
                    "—".to_string()
                } else {
                    entry.variants.join("，")
                };
                (entry.term.clone(), variants)
            })
            .collect();
    }

    fn save_dictionary(&mut self) {
        self.rebuild_dictionary_rows();
        match self.dictionary.save(&Dictionary::path_in(&self.home)) {
            Ok(()) => {
                // Hot-swap into the running session: corrections apply to the
                // very next partial/segment without reloading any model.
                if let Some(session) = &self.session {
                    session.set_dictionary(self.dictionary.clone());
                }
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
        let Some(edited_at) = self.last_edit else {
            return;
        };
        if edited_at.elapsed() < AUTO_LEARN_DELAY {
            return;
        }
        let outcome = self.dictionary.learn_outcome(&self.last, &self.corrected);
        if !outcome.applied.is_empty() {
            self.status = format!("已自动学习 {}", summarize_changes(&outcome.applied));
            self.save_dictionary();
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
        if !self.settings.hold_to_talk {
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
        let result = HoldListener::start(spec, move |event| {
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
                Event::Partial(text) => self.partial = text,
                Event::Final(text) => {
                    if self.mic_source && self.settings.type_at_cursor && !text.is_empty() {
                        if insert::foreground_blocks_typing() {
                            log_line(&self.home, "typing blocked: target window is elevated");
                            self.status =
                                "目标窗口以管理员身份运行，请在托盘菜单选择「以管理员身份重启」"
                                    .to_string();
                        } else {
                            self.enqueue_typing(text.clone());
                        }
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
                    if self.status.starts_with("正在听") {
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
                        self.settings.hold_key = label.clone();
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
                                && Store::required_for_dictation(need_speaker)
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
        if ui.window() == indicator_window() {
            self.indicator_ui(ui);
            return;
        }
        self.waker = Some(ui.waker());
        self.poll_events();
        self.poll_background();
        self.poll_auto_learn();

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
            match Tray::new(APP_ID, &mic_icon()) {
                Ok(tray) => {
                    log_line(&self.home, "tray ready");
                    tray.wake_with(app.waker());
                    tray.set_tooltip("本地语音输入");
                    tray.set_menu(&self.menu());
                    self.tray_recording = Some(false);
                    self.tray = Some(tray);
                }
                Err(error) => {
                    self.status = format!("托盘不可用：{error}");
                    self.open_settings(app);
                }
            }
        }

        self.ensure_hotkey();
        self.apply_runtime_settings();
        self.maybe_verify_unmarked();
        self.poll_enroll_recorder();
        self.maybe_idle_unload();

        if let Some(receiver) = &self.hotkey_events {
            let mut held = Vec::new();
            while let Ok(event) = receiver.try_recv() {
                held.push(event);
            }
            let toggling = self.settings.trigger_mode == "toggle";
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
                                self.press();
                            }
                        } else {
                            self.press();
                        }
                    }
                    HoldEvent::Up => {
                        if !toggling {
                            self.release();
                        }
                    }
                }
            }
        }

        if self.show_indicator && !self.indicator_open {
            let (x, y) = cursor_position();
            app.open_window(
                indicator_window(),
                Options::new("")
                    .size(45, 45)
                    .position(x as i32 + 16, y as i32 + 16)
                    .decorations(false)
                    .transparent(true)
                    .always_on_top(true)
                    .click_through(true)
                    .skip_taskbar(true)
                    .focused(false),
            );
            self.indicator_open = true;
        } else if !self.show_indicator && self.indicator_open {
            app.close_window(indicator_window());
            self.indicator_open = false;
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
    fn start_key_capture(&mut self) {
        if self.capturing {
            return;
        }
        self.reset_hotkey();
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        self.capturing = true;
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

    fn enqueue_typing(&mut self, text: String) {
        if self.type_tx.is_none() {
            let (text_tx, text_rx) = mpsc::channel::<String>();
            let (result_tx, result_rx) = mpsc::channel();
            let waker = self.waker.clone();
            std::thread::spawn(move || {
                while let Ok(text) = text_rx.recv() {
                    let result = insert::type_text(&text)
                        .map(|_| ())
                        .map_err(|error| format!("{error:#}"));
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
            if sender.send(text).is_err() {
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
                        !ok && Store::required_for_dictation(need_speaker)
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

fn cursor_position() -> (f32, f32) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut point = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut point) != 0 {
            let scale = GetDpiForSystem() as f32 / 96.0;
            let scale = if scale > 0.1 { scale } else { 1.0 };
            return (point.x as f32 / scale, point.y as f32 / scale);
        }
    }
    (200.0, 200.0)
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

fn mic_icon() -> Bitmap {
    const SIZE: usize = 32;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32;
            let fy = y as f32;
            let mut alpha = 0.0f32;

            let capsule = (4.0..=18.0).contains(&fy) && (fx - 15.5).abs() <= 4.0;
            if capsule {
                alpha = 1.0;
            }

            let dx = fx - 15.5;
            let arc_radius: f32 = 8.0;
            let inside_arc = dx * dx + (fy - 17.0) * (fy - 17.0) >= (arc_radius - 1.6).powi(2)
                && dx * dx + (fy - 17.0) * (fy - 17.0) <= (arc_radius + 1.2).powi(2)
                && fy >= 17.0;
            if inside_arc {
                alpha = 1.0;
            }

            let stem = (fx - 15.5).abs() <= 1.0 && (25.0..=28.0).contains(&fy);
            let base = (fx - 15.5).abs() <= 5.0 && (28.0..=29.2).contains(&fy);
            if stem || base {
                alpha = 1.0;
            }

            if alpha > 0.0 {
                let index = (y * SIZE + x) * 4;
                rgba[index] = 235;
                rgba[index + 1] = 240;
                rgba[index + 2] = 245;
                rgba[index + 3] = (alpha * 255.0) as u8;
            }
        }
    }
    Bitmap::from_rgba(SIZE as u32, SIZE as u32, rgba).expect("32x32 icon")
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
        Options::new("本地语音输入").app_id(APP_ID).icon(mic_icon()),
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
    fn sections_are_five_without_test_or_about() {
        let harness = harness("nav2");
        for label in ["识别", "按键设置", "个人词库", "声纹", "模型"] {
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
        let harness = harness("recog-controls");
        assert!(harness.find(Role::Switch, "显示实时草稿").is_some());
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
        harness.app.new_term = "JSON".to_string();
        harness.app.new_variant = "杰森，jason".to_string();
        harness.click(Role::Button, "添加");
        let saved = Dictionary::load(&Dictionary::path_in(&home));
        assert_eq!(saved.entries.len(), 1);
        assert_eq!(saved.entries[0].term, "JSON");
        assert_eq!(saved.entries[0].variants, vec!["杰森", "jason"]);
    }
}
