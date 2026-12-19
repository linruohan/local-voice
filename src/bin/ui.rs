#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use cpui::{App, AppControl, Bitmap, Color, IconName, Options, Ui, Waker, Window};
use cpui_desktop::{Acquired, SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu};
use local_voice::abi::{abi_offsets_ok, resolve_lib_dir};
use local_voice::audio::TARGET_RATE;
use local_voice::config::{settings_path, Settings};
use local_voice::dictionary::{Change, Dictionary};
use local_voice::enroll::{self, Recorder};
use local_voice::hotkey::{HoldEvent, HoldListener, KeySpec};
use local_voice::insert;
use local_voice::mic::{Event, Session, SessionConfig};
use local_voice::models::Store;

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
    store: Store,
    lib_dir: Option<PathBuf>,
    sherpa_version: Option<String>,
    models: Vec<(&'static str, bool)>,
    section: Section,
    devices: Vec<String>,
    clips: Vec<Vec<f32>>,
    recorder: Option<Recorder>,
    enrolling: bool,
    enroll_rx: Option<Receiver<EnrollMsg>>,
    downloading: bool,
    download_rx: Option<Receiver<String>>,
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
}

impl VoiceApp {
    fn new(home: PathBuf, instance: Option<SingleInstance>) -> Self {
        let settings = Settings::load(&settings_path(&home));
        let store = Store::with_models_dir(home.clone(), settings.models_path(&home));
        let dictionary = Dictionary::load(&Dictionary::path_in(&home));
        let lib_dir = resolve_lib_dir(None).ok();
        // The sherpa version is reported by the session once the engine has
        // loaded; no extra DLL load at startup.
        let sherpa_version = None;
        let models = store
            .statuses()
            .into_iter()
            .map(|(asset, installed)| (asset.file, installed))
            .collect();
        let devices = enroll::input_devices();

        let mut app = Self {
            home,
            settings,
            dictionary,
            store,
            lib_dir,
            sherpa_version,
            models,
            section: Section::Recognition,
            devices,
            clips: Vec::new(),
            recorder: None,
            enrolling: false,
            enroll_rx: None,
            downloading: false,
            download_rx: None,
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
            status: "空闲".to_string(),
            saved: true,
            new_term: String::new(),
            new_variant: String::new(),
            last_edit: None,
            session_signature: String::new(),
        };
        app.settings.clamp();
        if !abi_offsets_ok() {
            app.model_problem = Some(
                "sherpa DLL 与程序的结构定义不匹配，请用 scripts/fetch-sherpa.ps1 重新获取"
                    .to_string(),
            );
            app.status = "DLL 版本不匹配".to_string();
        }
        app.session_signature = app.session_signature();
        app
    }

    fn refresh_models(&mut self) {
        self.models = self
            .store
            .statuses()
            .into_iter()
            .map(|(asset, installed)| (asset.file, installed))
            .collect();
    }

    fn missing_models(&self) -> usize {
        self.models.iter().filter(|(_, ok)| !ok).count()
    }

    fn save_settings(&mut self) {
        self.settings.clamp();
        let models = self.settings.models_path(&self.home);
        if models != self.store.models_dir() {
            self.store = Store::with_models_dir(self.home.clone(), models);
            self.refresh_models();
            self.reset_session();
        }
        match self.settings.save(&settings_path(&self.home)) {
            Ok(()) => {
                self.saved = true;
                self.status = "设置已保存".to_string();
                self.reset_hotkey();
                self.check_session_signature();
            }
            Err(error) => self.status = format!("保存失败：{error}"),
        }
    }

    fn save_dictionary(&mut self) {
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

    /// Settings that require rebuilding the engine session when they change;
    /// the dictionary is deliberately excluded because it hot-swaps.
    fn session_signature(&self) -> String {
        let thresholds = self.settings.gate_thresholds();
        let thresholds = format!("{}/{}", thresholds.threshold, thresholds.continue_threshold);
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.settings.device_name().unwrap_or_default(),
            self.settings.language_hint().unwrap_or_default(),
            self.settings.threads,
            self.settings
                .voiceprint()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            thresholds,
            self.settings.use_vad,
        )
    }

    /// Rebuild the session when engine-relevant settings changed since the
    /// last check; otherwise device/language/threads changes would silently
    /// keep using the old session.
    fn check_session_signature(&mut self) {
        let signature = self.session_signature();
        if signature != self.session_signature {
            self.session_signature = signature;
            self.reset_session();
        }
    }

    fn session_config(&self) -> SessionConfig {
        SessionConfig {
            home: self.home.clone(),
            models_dir: self.store.models_dir().to_path_buf(),
            lib_dir: self.lib_dir.clone(),
            device: self.settings.device_name(),
            language: self.settings.language_hint(),
            threads: self.settings.threads.max(1),
            voiceprint: self.settings.voiceprint(),
            strictness: self.settings.gate_thresholds(),
            dictionary: Arc::new(RwLock::new(self.dictionary.clone())),
            use_vad: self.settings.use_vad,
        }
    }

    fn ensure_session(&mut self) {
        if let Some(session) = &self.session {
            if !session.is_finished() {
                return;
            }
        }
        if let Some(problem) = &self.model_problem {
            self.status = problem.clone();
            return;
        }
        if !self.store.all_present() {
            self.status = "模型不完整，去「模型」里补齐".to_string();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let config = self.session_config();
        let session = Session::start(config, false, move |event| {
            let _ = sender.send(event);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
        self.session = Some(Arc::new(session));
        self.receiver = Some(receiver);
        self.mic_source = true;
        self.ready = false;
        self.status = "正在加载模型…".to_string();
    }

    fn reset_session(&mut self) {
        self.hotkey = None;
        self.hotkey_events = None;
        self.hotkey_name = None;
        self.session = None;
        self.receiver = None;
        self.ready = false;
        self.recording = false;
    }

    fn reset_hotkey(&mut self) {
        self.hotkey = None;
        self.hotkey_events = None;
        self.hotkey_name = None;
    }

    fn press(&mut self) {
        log_line(&self.home, "start capture");
        self.ensure_session();
        let Some(session) = &self.session else {
            return;
        };
        if !self.ready {
            self.status = "模型还在加载，稍等一下".to_string();
            return;
        }
        session.press();
        self.recording = true;
        self.show_indicator = true;
        self.status = "正在听…".to_string();
    }

    fn release(&mut self) {
        log_line(&self.home, "stop capture");
        if let Some(session) = &self.session {
            session.release();
        }
        self.recording = false;
        self.show_indicator = false;
        self.status = "已停止".to_string();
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
        let spec = match KeySpec::parse(&self.settings.hold_key) {
            Ok(spec) => spec,
            Err(error) => {
                self.status = format!("按键无法识别：{error}");
                return;
            }
        };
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
                log_line(&self.home, &format!("hotkey registered {}", spec.label()));
                self.hotkey = Some(listener);
                self.hotkey_events = Some(receiver);
                self.hotkey_name = Some(spec.label().to_string());
                self.status = format!("按住 {} 说话", spec.label());
            }
            Err(error) => {
                log_line(&self.home, &format!("hotkey failed: {error}"));
                self.status = format!("无法注册按键：{error}");
                self.hotkey_name = None;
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
                    self.status = "就绪".to_string();
                }
                Event::Status(message) => {
                    log_line(&self.home, &format!("status: {message}"));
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
                        } else if let Err(error) = insert::type_text(&text) {
                            log_line(&self.home, &format!("typing failed: {error:#}"));
                            self.status = format!("无法输入到光标：{error}");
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
                    if self.show_indicator {
                        continue;
                    }
                    self.recording = false;
                    if self.status.starts_with("正在听") {
                        self.status = "已停止".to_string();
                    }
                }
            }
        }
    }

    fn poll_background(&mut self) {
        if let Some(receiver) = &self.download_rx {
            let mut lines = Vec::new();
            while let Ok(line) = receiver.try_recv() {
                lines.push(line);
            }
            for line in lines {
                if line == "done" {
                    self.downloading = false;
                    self.download_rx = None;
                    self.reset_session();
                    self.verify_models();
                    if self.model_problem.is_none() {
                        self.status = "模型下载完成，检测通过".to_string();
                    }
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
                        self.saved = false;
                        self.reset_hotkey();
                        self.status = format!("按键改为 {label}");
                    }
                    Err(error) => {
                        self.status = format!("按键捕获失败：{error}");
                    }
                }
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
                        self.save_settings();
                        self.clips.clear();
                        self.status = format!("声纹已保存（{dim} 维，{clips} 段）");
                    }
                    EnrollMsg::Failed(error) => {
                        self.status = format!("声纹生成失败：{error}");
                    }
                }
            }
        }
    }

    fn download_models(&mut self) {
        if self.downloading {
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

        std::thread::spawn(move || {
            let result = store.download_hf(|file, done, total| {
                let percent = if total > 0 {
                    done as f64 * 100.0 / total as f64
                } else {
                    0.0
                };
                let _ = sender2.send(format!(
                    "下载 {file} {percent:.0}%（{:.1}/{:.1} MB）",
                    done as f64 / 1_048_576.0,
                    total as f64 / 1_048_576.0
                ));
                if let Some(waker) = &waker {
                    waker.wake();
                }
            });

            match result.and_then(|_| store.verify().map(|_| ())) {
                Ok(()) => {
                    let _ = sender.send("done".to_string());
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

    fn start_enrollment(&mut self) {
        if self.enrolling {
            return;
        }
        if self.clips.len() < 3 {
            self.status = "先录 3 段".to_string();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let store =
            Store::with_models_dir(self.home.clone(), self.store.models_dir().to_path_buf());
        let lib_dir = self.lib_dir.clone();
        let clips = self.clips.clone();
        let output = PathBuf::from(self.settings.voiceprint_path.trim());
        let output = if output.as_os_str().is_empty() {
            self.home.join("voiceprint.json")
        } else {
            output
        };
        self.enrolling = true;
        self.enroll_rx = Some(receiver);
        self.status = "正在生成声纹…".to_string();

        std::thread::spawn(move || {
            let message = match enroll::build_voiceprint(&store, lib_dir.as_deref(), &clips) {
                Ok(result) => match result.voiceprint.save(&output) {
                    Ok(()) => {
                        EnrollMsg::Done(output, result.voiceprint.dim, result.voiceprint.clips)
                    }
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

    fn menu(&self) -> TrayMenu {
        let menu = TrayMenu::new().item(TrayItem::new(MENU_OPEN, "打开设置"));
        let menu = if insert::is_elevated() {
            menu
        } else {
            menu.item(TrayItem::new(MENU_RESTART_ELEVATED, "以管理员身份重启"))
        };
        menu.separator().item(TrayItem::new(MENU_QUIT, "退出"))
    }

    fn sync_tray_menu(&mut self) {
        let Some(tray) = &self.tray else {
            return;
        };
        if self.tray_recording == Some(self.recording) {
            return;
        }
        tray.set_menu(&self.menu());
        self.tray_recording = Some(self.recording);
    }

    fn open_settings(&self, app: &mut AppControl<'_>) {
        app.open_window(
            WINDOW,
            Options::new("本地语音输入")
                .app_id(APP_ID)
                .size(920, 660)
                .min_size(760, 520)
                .icon(mic_icon()),
        );
    }

    fn status_bar(&self, ui: &mut Ui<'_>) {
        ui.column().gap(4).w_fill().children(|ui| {
            ui.row().gap(10).w_fill().children(|ui| {
                ui.text(&self.status).muted();
                ui.spacer();
                if !self.saved {
                    ui.text("有未保存的修改").muted();
                }
                if self.missing_models() > 0 {
                    ui.badge(format!("缺 {} 个模型", self.missing_models()))
                        .danger();
                }
            });
            if let Some(problem) = &self.model_problem {
                ui.text(problem).text_color(Color::hex(0xF87171));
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
                        if ui.button("保存设置").clicked() {
                            self.save_settings();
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
        if self.recording {
            self.release();
        }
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

        self.ensure_session();
        self.ensure_hotkey();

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
                    self.release();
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
                    self.release();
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
    fn indicator_ui(&mut self, ui: &mut Ui<'_>) {
        ui.column()
            .fill()
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.icon(IconName::Mic)
                    .size(45)
                    .text_color(Color::hex(0x22C55E));
            });
    }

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

    fn verify_models(&mut self) {
        match self.store.verify() {
            Ok(results) => {
                let bad: Vec<String> = results
                    .iter()
                    .filter(|(_, ok)| !ok)
                    .map(|(file, _)| file.clone())
                    .collect();
                if bad.is_empty() {
                    self.model_problem = None;
                    self.status = "模型检测通过".to_string();
                } else {
                    self.model_problem = Some(format!("模型不完整或校验失败：{}", bad.join("，")));
                    self.status = "模型检测失败".to_string();
                }
            }
            Err(error) => {
                self.model_problem = Some(format!("模型检测失败：{error:#}"));
                self.status = "模型检测失败".to_string();
            }
        }
        self.refresh_models();
    }
    fn auto_save(&mut self) {
        if self.saved {
            return;
        }
        self.settings.clamp();
        let models = self.settings.models_path(&self.home);
        if models != self.store.models_dir() {
            self.store = Store::with_models_dir(self.home.clone(), models);
            self.refresh_models();
            self.reset_session();
        }
        if self.settings.save(&settings_path(&self.home)).is_ok() {
            self.saved = true;
            self.check_session_signature();
        }
    }

    fn section_recognition(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.form().children(|ui| {
                let languages: Vec<(String, &str)> = vec![
                    ("auto".to_string(), "自动"),
                    ("zh".to_string(), "中文"),
                    ("en".to_string(), "英语"),
                    ("ja".to_string(), "日语"),
                    ("ko".to_string(), "韩语"),
                    ("yue".to_string(), "粤语"),
                ];
                ui.field("语言").children(|ui| {
                    if ui.select(&mut self.settings.language, &languages).changed() {
                        self.saved = false;
                    }
                });
                ui.field("线程数")
                    .description("SenseVoice 推理线程，最多 4 个")
                    .children(|ui| {
                        let mut threads = self.settings.threads;
                        if ui.slider(&mut threads, 1..=4).changed() {
                            self.settings.threads = threads;
                            self.saved = false;
                        }
                    });
                ui.field("断句")
                    .description("边说边断句，逐句出字；关闭后松开按键一次性识别整段（最长 30 秒）")
                    .children(|ui| {
                        if ui.switch(&mut self.settings.use_vad, "启用 VAD").changed() {
                            self.saved = false;
                        }
                    });
            });
        });

        if !self.last.is_empty() {
            ui.text("最近一次识别").muted();
            ui.text(&self.last);
        }
    }

    fn section_hold(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("听写只由按键触发；按键全局生效，任意窗口都能用。")
                .muted();
            ui.form().children(|ui| {
                ui.field("启用").children(|ui| {
                    if ui
                        .switch(&mut self.settings.hold_to_talk, "按键触发听写")
                        .changed()
                    {
                        self.saved = false;
                        self.reset_hotkey();
                    }
                });
                ui.field("触发方式")
                    .description(
                        "按住：按下说话、松开立刻识别；按一下：按一次开始，再按一次停止并识别",
                    )
                    .children(|ui| {
                        let changed =
                            ui.segmented(&mut self.settings.trigger_mode)
                                .children(|group| {
                                    group.item("hold".to_string(), "按住说话");
                                    group.item("toggle".to_string(), "按一下开关");
                                });
                        if changed {
                            self.saved = false;
                            self.reset_hotkey();
                        }
                    });
                ui.field("按键").children(|ui| {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(if self.capturing {
                            "请按下新按键…".to_string()
                        } else {
                            self.hotkey_name
                                .clone()
                                .unwrap_or_else(|| self.settings.hold_key.clone())
                        });
                        ui.spacer();
                        if ui
                            .button(if self.capturing {
                                "取消"
                            } else {
                                "按下新按键"
                            })
                            .clicked()
                        {
                            if self.capturing {
                                self.capturing = false;
                                self.capture_rx = None;
                            } else {
                                self.start_key_capture();
                            }
                        }
                    });
                });
                let presets: Vec<(String, String)> = [
                    "F8",
                    "F9",
                    "F10",
                    "F11",
                    "F12",
                    "RightCtrl",
                    "RightAlt",
                    "CapsLock",
                    "Space",
                ]
                .iter()
                .map(|name| (name.to_string(), name.to_string()))
                .collect();
                ui.field("常用按键").children(|ui| {
                    let mut value = self.settings.hold_key.clone();
                    if ui.select(&mut value, &presets).changed() {
                        self.settings.hold_key = value;
                        self.saved = false;
                        self.reset_hotkey();
                        self.status = format!("按键改为 {}", self.settings.hold_key);
                    }
                });
                ui.field("输出")
                    .description("识别完成后把文字输入到当前光标位置")
                    .children(|ui| {
                        if ui
                            .switch(&mut self.settings.type_at_cursor, "输入到光标位置")
                            .changed()
                        {
                            self.saved = false;
                        }
                    });
            });
            let label = self
                .hotkey_name
                .clone()
                .unwrap_or_else(|| self.settings.hold_key.clone());
            let mode = if self.settings.trigger_mode == "toggle" {
                "按一下开关"
            } else {
                "按住说话"
            };
            if self.hotkey.is_some() {
                ui.text(format!("当前按键：{label}（{mode}，已生效）"));
            } else {
                ui.text("按键尚未生效，检查按键名或保存设置").muted();
            }
        });
    }

    fn section_dictionary(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.row().w_fill().children(|ui| {
                ui.text(format!(
                    "{} 词 / {} 种错法",
                    self.dictionary.entries.len(),
                    self.dictionary.variant_count()
                ))
                .muted();
                ui.spacer();
            });
            ui.text("把「杰森」改成「JSON」这类同音错词，识别后就地替换；多种错法用逗号分隔。")
                .muted();
            ui.row().gap(16).children(|ui| {
                if ui
                    .switch(&mut self.dictionary.enabled, "启用纠偏")
                    .changed()
                {
                    self.save_dictionary();
                }
                if ui
                    .switch(&mut self.dictionary.auto_learn, "自动学习")
                    .changed()
                {
                    self.save_dictionary();
                }
            });

            ui.row().gap(8).w_fill().children(|ui| {
                ui.text_input(&mut self.new_term)
                    .placeholder("词条，如 JSON");
                ui.text_input(&mut self.new_variant)
                    .placeholder("常见错法，如 杰森（可留空）");
                if ui.button("添加").clicked() {
                    let term = self.new_term.trim().to_string();
                    let variant = self.new_variant.trim().to_string();
                    if term.is_empty() {
                        self.status = "先填词条".to_string();
                    } else {
                        self.dictionary.add_term(&term);
                        if !variant.is_empty() {
                            self.dictionary.add_variants(&term, &variant);
                        }
                        self.new_term.clear();
                        self.new_variant.clear();
                        self.save_dictionary();
                    }
                }
            });

            ui.separator();
            ui.text("错词纠偏：改好下面的文本，词库记住这处差别（停顿两秒后自动学习）")
                .muted();
            if ui.text_input(&mut self.corrected).w_fill().changed() {
                self.corrected_dirty = true;
                self.last_edit = Some(Instant::now());
            }
            ui.row().gap(8).children(|ui| {
                if ui.button("学习这处修改").clicked() {
                    let outcome = self.dictionary.learn_outcome(&self.last, &self.corrected);
                    if !outcome.applied.is_empty() {
                        self.status = format!("学到 {}", summarize_changes(&outcome.applied));
                        self.save_dictionary();
                        self.sync_corrected_to_last();
                    } else if !outcome.known.is_empty() {
                        self.status = format!(
                            "这处差别词库已经记过了：{}",
                            summarize_changes(&outcome.known)
                        );
                        self.sync_corrected_to_last();
                    } else {
                        self.status = "没有可以学习的新差别".to_string();
                    }
                }
                if ui.button("按词库重写").clicked() {
                    self.corrected = self.dictionary.correct(&self.last);
                    self.corrected_mirror = self.corrected.clone();
                    self.corrected_dirty = self.corrected != self.last;
                }
            });

            ui.separator();
            ui.text(format!(
                "已添加（保存在 {}）",
                Dictionary::path_in(&self.home).display()
            ))
            .muted();

            if self.dictionary.entries.is_empty() {
                ui.text("还没有词条").muted();
            } else {
                let entries = self.dictionary.entries.clone();
                let mut remove: Option<String> = None;
                for entry in entries.iter() {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(&entry.term);
                        ui.text(if entry.variants.is_empty() {
                            "—".to_string()
                        } else {
                            entry.variants.join("，")
                        })
                        .muted();
                        ui.spacer();
                        if ui.button("删除").small().clicked() {
                            remove = Some(entry.term.clone());
                        }
                    });
                }
                if let Some(term) = remove {
                    self.dictionary.remove(&term);
                    self.save_dictionary();
                }
            }
        });
    }

    fn section_voiceprint(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.text("请用平常的语气朗读下面 3 段文字。每段最多录音 30 秒，读完点「结束录音」。请在平时使用语音输入的地方录制，避免其他人同时说话。")
                .muted();
            ui.switch(&mut self.settings.use_voiceprint, "启用声纹门控");

            ui.row().gap(8).w_fill().children(|ui| {
                let options: Vec<(String, String)> =
                    std::iter::once(("".to_string(), "系统默认".to_string()))
                        .chain(self.devices.iter().map(|name| (name.clone(), name.clone())))
                        .collect();
                if ui.select(&mut self.settings.device, &options).changed() {
                    self.saved = false;
                }
                if ui.button("刷新设备").small().clicked() {
                    self.devices = enroll::input_devices();
                    self.status = format!("找到 {} 个输入设备", self.devices.len());
                }
            });

            for (index, &passage) in PASSAGES.iter().enumerate() {
                ui.card().p(12).gap(6).w_fill().children(|ui| {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(format!("第 {} / 3 段", index + 1));
                        if let Some(clip) = self.clips.get(index) {
                            let seconds = clip.len() as f32 / TARGET_RATE as f32;
                            ui.text(format!("已录好 {seconds:.1} 秒")).muted();
                            ui.spacer();
                            if ui.button("重录").small().clicked() {
                                self.clips.remove(index);
                            }
                        } else {
                            ui.spacer();
                            let busy = self.recorder.is_some();
                            if self.recorder.is_some() && self.clips.len() == index {
                                if ui.button("结束录音").primary().clicked() {
                                    if let Some(mut recorder) = self.recorder.take() {
                                        match recorder.stop() {
                                            Ok(samples) => {
                                                let seconds =
                                                    samples.len() as f32 / TARGET_RATE as f32;
                                                if seconds < 2.0 {
                                                    self.status = "这段太短，至少 2 秒".to_string();
                                                } else {
                                                    self.clips.push(samples);
                                                    self.status = "这段已录好".to_string();
                                                }
                                            }
                                            Err(error) => self.status = format!("录制失败：{error}"),
                                        }
                                    }
                                }
                            } else if !busy && ui.button("开始朗读").clicked() {
                                match Recorder::start(
                                    self.settings.device_name().as_deref(),
                                    30.0,
                                ) {
                                    Ok(recorder) => {
                                        self.recorder = Some(recorder);
                                        self.status = "正在录音，读完后点「结束录音」".to_string();
                                    }
                                    Err(error) => self.status = format!("无法录音：{error}"),
                                }
                            } else if busy {
                                ui.text("先完成上一段").muted();
                            }
                        }
                    });
                    ui.text(passage).muted();
                });
            }

            ui.row().gap(8).children(|ui| {
                let ready = self.clips.len() == 3 && !self.enrolling;
                if ui
                    .button("生成并保存声纹")
                    .primary()
                    .disabled(!ready)
                    .clicked()
                {
                    self.start_enrollment();
                }
                if ui
                    .button("清空录制")
                    .disabled(self.clips.is_empty())
                    .clicked()
                {
                    self.clips.clear();
                    self.status = "已清空录制".to_string();
                }
                if self.enrolling {
                    ui.text("正在生成…").muted();
                }
            });

            ui.field("声纹文件")
                .description("默认保存在程序数据目录，可改成任意路径")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.voiceprint_path)
                        .placeholder("voiceprint.json")
                        .changed()
                    {
                        self.saved = false;
                    }
                });
        });
    }

    fn section_models(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.field("模型目录")
                .description("留空用默认 %APPDATA%\\local-voice\\models")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.models_dir)
                        .placeholder("默认目录")
                        .changed()
                    {
                        self.saved = false;
                    }
                });
            ui.text(self.store.models_dir().display().to_string())
                .muted();

            for (file, installed) in &self.models {
                ui.row().gap(8).w_fill().children(|ui| {
                    ui.text(*file);
                    ui.spacer();
                    if *installed {
                        ui.badge("检测通过").success();
                    } else {
                        ui.badge("错误").danger();
                    }
                });
            }

            if let Some(problem) = &self.model_problem {
                ui.text(problem).text_color(Color::hex(0xF87171));
            }

            ui.row().gap(8).children(|ui| {
                if ui
                    .button("下载缺失模型")
                    .primary()
                    .disabled(self.downloading)
                    .clicked()
                {
                    self.download_models();
                }
                if ui.button("检测模型").clicked() {
                    self.verify_models();
                }
                if ui.button("重新检测").clicked() {
                    self.refresh_models();
                    self.status = "已重新检测".to_string();
                }
                if self.downloading {
                    ui.text("下载中…").muted();
                }
            });
            ui.text("下载源：HuggingFace（自动 sha256 校验，下载完再整体检查一次）")
                .muted();
        });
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
    let path = home.join("app.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "[{}] {message}", timestamp());
    }
}

fn timestamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}", now.as_secs())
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
        let errors = harness
            .all(Role::Label)
            .iter()
            .filter(|element| element.name() == Some("错误"))
            .count();
        assert!(errors >= 1, "expected at least one error badge");
        harness.app.verify_models();
        harness.frame();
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
        assert!(harness.find(Role::TextInput, "模型目录").is_some());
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
        harness.click(Role::Button, "保存设置");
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
        harness.click(Role::Button, "保存设置");
        let text = std::fs::read_to_string(settings_path(&home)).unwrap_or_default();
        assert!(text.contains("hold_key"));
        assert!(text.contains("custom-models"));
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
