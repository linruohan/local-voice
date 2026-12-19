use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use cpui::{App, AppControl, Bitmap, Options, Ui, Waker, Window};
use cpui_desktop::{Tray, TrayEvent, TrayItem, TrayMenu};
use local_voice::abi::{resolve_lib_dir, Sherpa};
use local_voice::audio::{read_wav, to_target_rate, TARGET_RATE};
use local_voice::config::{settings_path, Settings};
use local_voice::dictionary::Dictionary;
use local_voice::gate::Voiceprint;
use local_voice::hotkey::{HoldEvent, HoldListener, KeySpec};
use local_voice::mic::{Event, Session, SessionConfig};
use local_voice::models::Store;
use local_voice::pipeline::{Engine, EngineOptions};

const APP_ID: &str = "dev.cindy.LocalVoice";
const WINDOW: Window = Window::MAIN;
const MENU_OPEN: &str = "open";
const MENU_START: &str = "start";
const MENU_STOP: &str = "stop";
const MENU_QUIT: &str = "quit";
const VISIBLE_TERMS: usize = 8;

struct VoiceApp {
    home: PathBuf,
    settings: Settings,
    dictionary: Dictionary,
    store: Store,
    lib_dir: Option<PathBuf>,
    sherpa_version: Option<String>,
    models: Vec<(&'static str, bool)>,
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
    ready: bool,
    partial: String,
    last: String,
    corrected: String,
    status: String,
    saved: bool,
    opened_once: bool,
    new_term: String,
    new_variant: String,
}

impl VoiceApp {
    fn new(home: PathBuf) -> Self {
        let store = Store::new(home.clone());
        let settings = Settings::load(&settings_path(&home));
        let dictionary = Dictionary::load(&Dictionary::path_in(&home));
        let lib_dir = resolve_lib_dir(None).ok();
        let sherpa_version = lib_dir
            .as_ref()
            .and_then(|dir| Sherpa::load(dir).ok())
            .map(|sherpa| sherpa.version());
        let models = store
            .statuses()
            .into_iter()
            .map(|(asset, installed)| (asset.file, installed))
            .collect();

        let mut app = Self {
            home,
            settings,
            dictionary,
            store,
            lib_dir,
            sherpa_version,
            models,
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
            ready: false,
            partial: String::new(),
            last: String::new(),
            corrected: String::new(),
            status: "空闲".to_string(),
            saved: true,
            opened_once: false,
            new_term: String::new(),
            new_variant: String::new(),
        };
        app.settings.clamp();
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

    fn save_settings(&mut self) {
        self.settings.clamp();
        match self.settings.save(&settings_path(&self.home)) {
            Ok(()) => {
                self.saved = true;
                self.status = "设置已保存".to_string();
                self.reset_hotkey();
            }
            Err(error) => self.status = format!("保存失败：{error}"),
        }
    }

    fn save_dictionary(&mut self) {
        match self.dictionary.save(&Dictionary::path_in(&self.home)) {
            Ok(()) => {
                self.status = "词库已保存".to_string();
                self.reset_session();
            }
            Err(error) => self.status = format!("词库保存失败：{error}"),
        }
    }

    fn session_config(&self) -> SessionConfig {
        SessionConfig {
            home: self.home.clone(),
            lib_dir: self.lib_dir.clone(),
            device: self.settings.device_name(),
            language: self.settings.language_hint(),
            threads: self.settings.threads.max(1),
            voiceprint: self.settings.voiceprint(),
            strictness: self.settings.gate_thresholds(),
            dictionary: self.dictionary.clone(),
        }
    }

    fn ensure_session(&mut self) {
        if let Some(session) = &self.session {
            if !session.is_finished() {
                return;
            }
        }
        if !self.store.all_present() {
            self.status = "模型不完整，先在「模型」一节检查".to_string();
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
        self.ready = false;
        self.status = "正在加载模型…".to_string();
    }

    fn reset_session(&mut self) {
        self.hotkey = None;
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
        self.status = "正在听…".to_string();
    }

    fn release(&mut self) {
        if let Some(session) = &self.session {
            session.release();
        }
        self.recording = false;
        self.status = "已停止".to_string();
    }

    fn ensure_hotkey(&mut self) {
        if !self.settings.hold_to_talk {
            self.reset_hotkey();
            return;
        }
        let spec = match KeySpec::parse(&self.settings.hold_key) {
            Ok(spec) => spec,
            Err(error) => {
                self.status = format!("按键无法识别：{error}");
                return;
            }
        };
        if self.hotkey_name.as_deref() == Some(spec.label()) && self.hotkey.is_some() {
            return;
        }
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
                self.hotkey = Some(listener);
                self.hotkey_events = Some(receiver);
                self.hotkey_name = Some(spec.label().to_string());
                self.status = format!("按住 {} 说话", spec.label());
            }
            Err(error) => {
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
                    self.ready = true;
                    self.status = "就绪".to_string();
                }
                Event::Status(message) => self.status = message,
                Event::Partial(text) => self.partial = text,
                Event::Final(text) => {
                    if !text.is_empty() {
                        if self.last.is_empty() {
                            self.last = text.clone();
                        } else {
                            self.last = format!("{}\n{}", self.last, text);
                        }
                        self.corrected = self.last.clone();
                    }
                    self.partial.clear();
                }
                Event::Error(message) => self.status = message,
                Event::Stopped => {
                    self.recording = false;
                    if self.status.starts_with("正在听") {
                        self.status = "已停止".to_string();
                    }
                }
            }
        }
    }

    fn menu(&self) -> TrayMenu {
        let mut menu = TrayMenu::new()
            .item(TrayItem::new(MENU_OPEN, "打开设置"))
            .separator();
        if self.recording {
            menu = menu.item(TrayItem::new(MENU_STOP, "停止听写"));
        } else {
            menu = menu.item(TrayItem::new(MENU_START, "开始听写"));
        }
        menu.item(TrayItem::new(MENU_QUIT, "退出"))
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
                .size(780, 680)
                .min_size(600, 500)
                .icon(mic_icon()),
        );
    }

    fn section_header(&self, ui: &mut Ui<'_>) {
        ui.row().gap(10).w_fill().children(|ui| {
            ui.column().gap(2).children(|ui| {
                ui.title("本地语音输入");
                ui.text("SenseVoice Small · silero VAD · 声纹门控 · 个人词库，全部在本机运行")
                    .muted();
            });
            ui.spacer();
            if self.recording {
                ui.badge("听写中").danger();
            } else if self.ready {
                ui.badge("就绪").success();
            } else {
                ui.badge("空闲");
            }
        });
    }

    fn section_actions(&mut self, ui: &mut Ui<'_>) {
        ui.row().gap(8).children(|ui| {
            if self.recording {
                if ui.button("停止听写").danger().clicked() {
                    self.release();
                }
            } else if ui.button("开始听写").primary().clicked() {
                self.press();
            }
            if ui.button("保存设置").clicked() {
                self.save_settings();
            }
            if ui.button("重新检测模型").clicked() {
                self.refresh_models();
                self.status = "已重新检测模型".to_string();
            }
        });
    }

    fn section_recognition(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.heading("识别");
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
                    .description("先用 silero VAD 把语音切成句子，再逐段识别")
                    .children(|ui| {
                        if ui.switch(&mut self.settings.use_vad, "启用 VAD").changed() {
                            self.saved = false;
                        }
                    });
            });
        });
    }

    fn section_hold_to_talk(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.heading("按住说话");
            ui.text("按下开始录音，松开立刻停止；按键全局生效，不用切窗口。")
                .muted();
            ui.form().children(|ui| {
                ui.field("启用").children(|ui| {
                    if ui
                        .switch(&mut self.settings.hold_to_talk, "按住说话")
                        .changed()
                    {
                        self.saved = false;
                        self.reset_hotkey();
                    }
                });
                ui.field("按键")
                    .description("F1–F24、Ctrl、Alt、Shift、Space、CapsLock 或单个字母")
                    .children(|ui| {
                        if ui
                            .text_input(&mut self.settings.hold_key)
                            .placeholder("F8")
                            .changed()
                        {
                            self.saved = false;
                            self.reset_hotkey();
                        }
                    });
            });
            let label = self
                .hotkey_name
                .clone()
                .unwrap_or_else(|| self.settings.hold_key.clone());
            if self.hotkey.is_some() {
                ui.text(format!("当前按键：{label}（已生效）"));
            } else {
                ui.text("按键尚未生效，检查按键名或保存设置").muted();
            }
        });
    }

    fn section_voiceprint(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.heading("声纹");
            ui.text("只识别录入过的声音；不匹配的句子直接丢弃。")
                .muted();
            ui.switch(&mut self.settings.use_voiceprint, "启用声纹门控");
            ui.field("声纹文件")
                .description("由 `local-voice enroll --out voiceprint.json clip1 clip2 clip3` 生成")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.voiceprint_path)
                        .placeholder("voiceprint.json")
                        .changed()
                    {
                        self.saved = false;
                    }
                });
            ui.field("严格度").children(|ui| {
                let changed = ui
                    .segmented(&mut self.settings.strictness)
                    .children(|group| {
                        group.item("relaxed".to_string(), "宽松");
                        group.item("standard".to_string(), "标准");
                        group.item("strict".to_string(), "严格");
                    });
                if changed {
                    self.saved = false;
                }
            });
        });
    }

    fn section_dictionary(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.row().w_fill().children(|ui| {
                ui.heading("个人词库");
                ui.spacer();
                ui.text(format!(
                    "{} 词 / {} 种错法",
                    self.dictionary.entries.len(),
                    self.dictionary.variant_count()
                ))
                .muted();
            });
            ui.text("把「杰森」改成「JSON」这类同音错词，识别后就地替换。")
                .muted();
            ui.row().gap(16).children(|ui| {
                if ui.switch(&mut self.dictionary.enabled, "启用纠偏").changed() {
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
                ui.text_input(&mut self.new_term).placeholder("词条，如 JSON");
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
                            self.dictionary.add_variant(&term, &variant);
                        }
                        self.new_term.clear();
                        self.new_variant.clear();
                        self.save_dictionary();
                    }
                }
            });

            if self.dictionary.entries.is_empty() {
                ui.text("还没有词条").muted();
            } else {
                let entries = self.dictionary.entries.clone();
                let mut remove: Option<String> = None;
                for entry in entries.iter().take(VISIBLE_TERMS) {
                    ui.row().gap(8).w_fill().children(|ui| {
                        ui.text(&entry.term);
                        ui.text(if entry.variants.is_empty() {
                            "—".to_string()
                        } else {
                            entry.variants.join(" / ")
                        })
                        .muted();
                        ui.spacer();
                        if ui.button("删除").small().clicked() {
                            remove = Some(entry.term.clone());
                        }
                    });
                }
                if entries.len() > VISIBLE_TERMS {
                    ui.text(format!("还有 {} 条…", entries.len() - VISIBLE_TERMS))
                        .muted();
                }
                if let Some(term) = remove {
                    self.dictionary.remove(&term);
                    self.save_dictionary();
                }
            }

            ui.separator();
            ui.text("错词纠偏：改好下面的文本，让词库记住这处差别").muted();
            ui.text_input(&mut self.corrected).w_fill();
            ui.row().gap(8).children(|ui| {
                if ui.button("学习这处修改").clicked() {
                    let changes = self.dictionary.learn(&self.last, &self.corrected);
                    if changes.is_empty() {
                        self.status = "没有可以学习的新差别".to_string();
                    } else {
                        let summary: Vec<String> = changes
                            .iter()
                            .map(|change| format!("{}→{}", change.from, change.to))
                            .collect();
                        self.status = format!("学到 {}", summary.join("，"));
                        self.save_dictionary();
                    }
                }
                if ui.button("按词库重写").clicked() {
                    self.corrected = self.dictionary.correct(&self.last);
                }
            });
        });
    }

    fn section_microphone(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.heading("麦克风");
            ui.field("设备名")
                .description("留空使用系统默认输入设备")
                .children(|ui| {
                    if ui
                        .text_input(&mut self.settings.device)
                        .placeholder("默认")
                        .changed()
                    {
                        self.saved = false;
                    }
                });
            if let Some(version) = &self.sherpa_version {
                ui.text(format!("sherpa-onnx {version}")).muted();
            } else {
                ui.text("没找到 sherpa-onnx 动态库，先运行脚本或放好 libs/")
                    .muted();
            }
        });
    }

    fn section_models(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(10).w_fill().children(|ui| {
            ui.heading("模型");
            ui.text(self.store.models_dir().display().to_string()).muted();
            for (file, installed) in &self.models {
                ui.row().gap(8).w_fill().children(|ui| {
                    ui.text(*file);
                    ui.spacer();
                    if *installed {
                        ui.text("已安装").muted();
                    } else {
                        ui.badge("缺失").danger();
                    }
                });
            }
            ui.text("下载：local-voice models download --source hf（HuggingFace）")
                .muted();
        });
    }

    fn section_test(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(12).w_fill().children(|ui| {
            ui.heading("测试");
            ui.field("WAV 文件").children(|ui| {
                if ui
                    .text_input(&mut self.settings.wav_path)
                    .placeholder(r"C:\path\to\speech.wav")
                    .changed()
                {
                    self.saved = false;
                }
            });
            if ui.button("识别这个文件").clicked() {
                let path = PathBuf::from(self.settings.wav_path.trim());
                if path.as_os_str().is_empty() {
                    self.status = "先填一个 WAV 路径".to_string();
                } else if !path.is_file() {
                    self.status = format!("找不到 {}", path.display());
                } else {
                    self.transcribe_file(path);
                }
            }
        });
    }

    fn section_output(&mut self, ui: &mut Ui<'_>) {
        ui.card().p(16).gap(8).w_fill().children(|ui| {
            ui.row().w_fill().children(|ui| {
                ui.heading("结果");
                ui.spacer();
                if ui.button("清空").small().clicked() {
                    self.last.clear();
                    self.corrected.clear();
                    self.partial.clear();
                }
            });
            if !self.partial.is_empty() {
                ui.text(&self.partial).muted();
            }
            if self.last.is_empty() {
                ui.text("还没有识别结果").muted();
            } else {
                ui.text(&self.last);
            }
        });
    }

    fn status_bar(&self, ui: &mut Ui<'_>) {
        ui.row().gap(10).w_fill().children(|ui| {
            ui.text(&self.status).muted();
            ui.spacer();
            if !self.saved {
                ui.text("有未保存的修改").muted();
            }
            ui.text(settings_path(&self.home).display().to_string())
                .muted();
        });
    }

    fn transcribe_file(&mut self, path: PathBuf) {
        if self.recording {
            self.status = "正在听写，先停止再试".to_string();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let store = Store::new(self.home.clone());
        let language = self.settings.language_hint();
        let threads = self.settings.threads.max(1);
        let lib_dir = self.lib_dir.clone();
        let voiceprint = self.settings.voiceprint();
        let use_voiceprint = voiceprint.is_some();
        let strictness = self.settings.gate_thresholds();
        let dictionary = self.dictionary.clone();

        let _ = sender.send(Event::Status(format!(
            "识别 {}",
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default()
        )));
        if let Some(waker) = &waker {
            waker.wake();
        }

        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<String> {
                let clip = read_wav(&path)?;
                let samples = to_target_rate(&clip);
                let print = match voiceprint {
                    Some(path) => Some(Voiceprint::load(&path)?),
                    None => None,
                };
                let mut engine = Engine::new(EngineOptions {
                    lib_dir: lib_dir.as_deref(),
                    store: &store,
                    language: language.as_deref(),
                    threads,
                    need_vad: true,
                    need_speaker: use_voiceprint,
                })?;
                let report =
                    engine.transcribe(&samples, TARGET_RATE, true, print.as_ref(), strictness)?;
                Ok(dictionary.correct(&report.text))
            })();

            match result {
                Ok(text) => {
                    let _ = sender.send(Event::Final(text));
                }
                Err(error) => {
                    let _ = sender.send(Event::Error(format!("{error:#}")));
                }
            }
            let _ = sender.send(Event::Stopped);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });

        self.receiver = Some(receiver);
        self.partial.clear();
    }
}

impl App for VoiceApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.waker = Some(ui.waker());
        self.poll_events();

        ui.scroll().fill().p(20).gap(14).children(|ui| {
            self.section_header(ui);
            self.section_actions(ui);
            self.section_recognition(ui);
            self.section_hold_to_talk(ui);
            self.section_dictionary(ui);
            self.section_voiceprint(ui);
            self.section_microphone(ui);
            self.section_models(ui);
            self.section_test(ui);
            self.section_output(ui);
            ui.separator();
            self.status_bar(ui);
        });
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        if self.recording {
            self.release();
        }
        true
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.waker = Some(app.waker());
        if !self.opened_once {
            self.opened_once = true;
            self.open_settings(app);
        }

        if !self.tray_tried {
            self.tray_tried = true;
            match Tray::new(APP_ID, &mic_icon()) {
                Ok(tray) => {
                    tray.wake_with(app.waker());
                    tray.set_tooltip("本地语音输入");
                    tray.set_menu(&self.menu());
                    self.tray_recording = Some(false);
                    self.tray = Some(tray);
                }
                Err(error) => {
                    eprintln!("tray unavailable: {error}");
                    self.status = format!("托盘不可用：{error}");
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
            for event in held {
                match event {
                    HoldEvent::Down => self.press(),
                    HoldEvent::Up => self.release(),
                }
            }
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
                TrayEvent::Menu(id) if id == MENU_START => {
                    self.press();
                    self.open_settings(app);
                }
                TrayEvent::Menu(id) if id == MENU_STOP => self.release(),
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

        if self.tray.is_none() && app.windows().is_empty() {
            app.quit();
        }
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

            let capsule = fy >= 4.0 && fy <= 18.0 && (fx - 15.5).abs() <= 4.0;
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

            let stem = (fx - 15.5).abs() <= 1.0 && fy >= 25.0 && fy <= 28.0;
            let base = (fx - 15.5).abs() <= 5.0 && fy >= 28.0 && fy <= 29.2;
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
    let home = Store::resolve(None)
        .map(|store| store.home().to_path_buf())
        .unwrap_or_else(|_| PathBuf::from("."));
    let app = VoiceApp::new(home);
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
        Harness::with(Setup::new().size(780, 2400), VoiceApp::new(temp_home(tag)))
    }

    #[test]
    fn settings_sections_render() {
        let harness = harness("sections");
        for heading in [
            "识别",
            "按住说话",
            "个人词库",
            "声纹",
            "麦克风",
            "模型",
            "测试",
            "结果",
        ] {
            assert!(
                harness.find(Role::Heading, heading).is_some(),
                "missing heading {heading}"
            );
        }
        assert!(harness.find(Role::Button, "开始听写").is_some());
        assert!(harness.find(Role::Button, "保存设置").is_some());
        assert!(harness.find(Role::Button, "添加").is_some());
        assert!(harness.find(Role::Switch, "按住说话").is_some());
        assert!(harness.find(Role::Switch, "启用纠偏").is_some());
    }

    #[test]
    fn toggling_vad_marks_settings_unsaved() {
        let mut harness = harness("toggle");
        assert!(harness.app.saved);
        let before = harness.app.settings.use_vad;
        harness.click(Role::Switch, "启用 VAD");
        assert_ne!(harness.app.settings.use_vad, before);
        assert!(!harness.app.saved);
    }

    #[test]
    fn saving_writes_settings_json() {
        let home = temp_home("save");
        let mut harness =
            Harness::with(Setup::new().size(780, 2400), VoiceApp::new(home.clone()));
        harness.click(Role::Button, "保存设置");
        let path = settings_path(&home);
        assert!(path.is_file(), "expected {}", path.display());
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(text.contains("hold_key"));
        assert!(text.contains("strictness"));
    }

    #[test]
    fn adding_a_dictionary_term_persists_it() {
        let home = temp_home("dict");
        let mut harness =
            Harness::with(Setup::new().size(780, 2400), VoiceApp::new(home.clone()));
        harness.app.new_term = "JSON".to_string();
        harness.app.new_variant = "杰森".to_string();
        harness.click(Role::Button, "添加");
        let saved = Dictionary::load(&Dictionary::path_in(&home));
        assert_eq!(saved.entries.len(), 1);
        assert_eq!(saved.entries[0].term, "JSON");
        assert_eq!(saved.entries[0].variants, vec!["杰森".to_string()]);
    }

    #[test]
    fn learning_from_an_edit_updates_the_dictionary() {
        let home = temp_home("learn");
        let mut harness =
            Harness::with(Setup::new().size(780, 2400), VoiceApp::new(home.clone()));
        harness.app.last = "把这个杰森存一下".to_string();
        harness.app.corrected = "把这个 JSON 存一下".to_string();
        harness.click(Role::Button, "学习这处修改");
        let saved = Dictionary::load(&Dictionary::path_in(&home));
        assert!(saved
            .entries
            .iter()
            .any(|entry| entry.term == "JSON" && entry.variants.contains(&"杰森".to_string())));
    }
}
