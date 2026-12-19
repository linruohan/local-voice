use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use cpui::{App, AppControl, Bitmap, Options, Ui, Waker, Window};
use cpui_desktop::{Tray, TrayEvent, TrayItem, TrayMenu};
use local_voice::abi::{resolve_lib_dir, Sherpa};
use local_voice::audio::{read_wav, to_target_rate, TARGET_RATE};
use local_voice::config::{settings_path, Settings};
use local_voice::gate::{thresholds, Voiceprint};
use local_voice::mic::{Event, Session, SessionConfig};
use local_voice::models::{Store, ASSETS};
use local_voice::pipeline::{Engine, EngineOptions};

const APP_ID: &str = "dev.cindy.LocalVoice";
const WINDOW: Window = Window::MAIN;
const MENU_OPEN: &str = "open";
const MENU_START: &str = "start";
const MENU_STOP: &str = "stop";
const MENU_QUIT: &str = "quit";

struct VoiceApp {
    home: PathBuf,
    settings: Settings,
    store: Store,
    lib_dir: Option<PathBuf>,
    sherpa_version: Option<String>,
    models: Vec<(&'static str, bool)>,
    tray: Option<Tray>,
    tray_tried: bool,
    tray_running: Option<bool>,
    session: Option<Session>,
    receiver: Option<Receiver<Event>>,
    waker: Option<Waker>,
    listening: bool,
    partial: String,
    last: String,
    status: String,
    saved: bool,
    opened_once: bool,
}

impl VoiceApp {
    fn new(home: PathBuf) -> Self {
        let store = Store::new(home.join("models"));
        let settings = Settings::load(&settings_path(&home));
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
            store,
            lib_dir,
            sherpa_version,
            models,
            tray: None,
            tray_tried: false,
            tray_running: None,
            session: None,
            receiver: None,
            waker: None,
            listening: false,
            partial: String::new(),
            last: String::new(),
            status: "空闲".to_string(),
            saved: true,
            opened_once: false,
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

    fn save(&mut self) {
        self.settings.clamp();
        match self.settings.save(&settings_path(&self.home)) {
            Ok(()) => {
                self.saved = true;
                self.status = "设置已保存".to_string();
            }
            Err(error) => self.status = format!("保存失败：{error}"),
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
        }
    }

    fn start_listening(&mut self) {
        if self.listening {
            return;
        }
        if !self.store.all_present() {
            self.status = "模型不完整，先在「模型」一节检查".to_string();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let config = self.session_config();
        let session = Session::start(config, move |event| {
            let _ = sender.send(event);
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
        self.session = Some(session);
        self.receiver = Some(receiver);
        self.listening = true;
        self.partial.clear();
        self.status = "正在准备…".to_string();
    }

    fn stop_listening(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.stop();
        }
        self.receiver = None;
        self.listening = false;
        self.partial.clear();
        self.status = "已停止".to_string();
    }

    fn transcribe_file(&mut self, path: PathBuf) {
        if self.listening {
            self.status = "正在听写，先停止再试".to_string();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let waker = self.waker.clone();
        let mut config = self.session_config();
        config.device = None;
        let voiceprint = self.settings.voiceprint();
        let use_voiceprint = voiceprint.is_some();
        let strictness = config.strictness;
        let store = Store::new(self.home.join("models"));
        let language = config.language.clone();
        let threads = config.threads;
        let lib_dir = config.lib_dir.clone();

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
                    threads: threads.max(1),
                    need_vad: true,
                    need_speaker: use_voiceprint,
                })?;
                let report =
                    engine.transcribe(&samples, TARGET_RATE, true, print.as_ref(), strictness)?;
                Ok(report.text)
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

    fn poll_events(&mut self) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push(event);
        }
        if events.is_empty() {
            return;
        }
        let mut stopped = false;
        for event in events {
            match event {
                Event::Status(message) => self.status = message,
                Event::Partial(text) => self.partial = text,
                Event::Final(text) => {
                    if !text.is_empty() {
                        if self.last.is_empty() {
                            self.last = text;
                        } else {
                            self.last = format!("{}\n{}", self.last, text);
                        }
                    }
                    self.partial.clear();
                }
                Event::Error(message) => self.status = message,
                Event::Stopped => stopped = true,
            }
        }
        if stopped {
            self.receiver = None;
            if let Some(session) = &self.session {
                if session.is_finished() {
                    self.session = None;
                    self.listening = false;
                    if self.status.starts_with("正在监听") {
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
        if self.listening {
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
        if self.tray_running == Some(self.listening) {
            return;
        }
        tray.set_menu(&self.menu());
        self.tray_running = Some(self.listening);
    }

    fn open_settings(&self, app: &mut AppControl<'_>) {
        app.open_window(
            WINDOW,
            Options::new("本地语音输入")
                .app_id(APP_ID)
                .size(760, 640)
                .min_size(560, 480)
                .icon(mic_icon()),
        );
    }

    fn section_header(&self, ui: &mut Ui<'_>) {
        ui.row().gap(10).w_fill().children(|ui| {
            ui.column().gap(2).children(|ui| {
                ui.title("本地语音输入");
                ui.text("SenseVoice Small · silero VAD · 声纹门控，全部在本机运行")
                    .muted();
            });
            ui.spacer();
            if self.listening {
                ui.badge("监听中").success();
            } else {
                ui.badge("空闲");
            }
        });
    }

    fn section_actions(&mut self, ui: &mut Ui<'_>) {
        ui.row().gap(8).children(|ui| {
            if self.listening {
                if ui.button("停止听写").danger().clicked() {
                    self.stop_listening();
                }
            } else if ui.button("开始听写").primary().clicked() {
                self.start_listening();
            }
            if ui.button("保存设置").clicked() {
                self.save();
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
            let hint = match self.settings.strictness.as_str() {
                "relaxed" => "阈值 0.42，环境嘈杂时更容易通过",
                "strict" => "阈值 0.55，只接受高度相似的声音",
                _ => "阈值 0.50，默认",
            };
            ui.text(hint).muted();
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
            ui.text("缺失时运行：local-voice models import \"%APPDATA%\\Cindy\\voice-models\"")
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
}

impl App for VoiceApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.waker = Some(ui.waker());
        self.poll_events();

        ui.scroll().fill().p(20).gap(14).children(|ui| {
                    self.section_header(ui);
                    self.section_actions(ui);
                    self.section_recognition(ui);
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
        if self.listening {
            self.stop_listening();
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
                    eprintln!("tray icon ready");
                    tray.wake_with(app.waker());
                    tray.set_tooltip("本地语音输入");
                    tray.set_menu(&self.menu());
                    self.tray_running = Some(false);
                    self.tray = Some(tray);
                }
                Err(error) => {
                    eprintln!("tray unavailable: {error}");
                    self.status = format!("托盘不可用：{error}");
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
                    self.start_listening();
                    self.open_settings(app);
                }
                TrayEvent::Menu(id) if id == MENU_STOP => self.stop_listening(),
                TrayEvent::Menu(id) if id == MENU_QUIT => {
                    self.stop_listening();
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
    eprintln!("starting local-voice-ui home={}", home.display());
    let app = VoiceApp::new(home);
    cpui::run_in_background(
        Options::new("本地语音输入").app_id(APP_ID).icon(mic_icon()),
        app,
    )
}

#[allow(dead_code)]
fn defaults_match_cli() -> bool {
    thresholds("standard").is_ok()
        && ASSETS.iter().all(|asset| !asset.file.is_empty())
        && Path::new(".").exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui_test::{Harness, Role};

    fn temp_home(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("local-voice-ui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn harness(tag: &str) -> Harness<VoiceApp> {
        Harness::new(VoiceApp::new(temp_home(tag)))
    }

    #[test]
    fn settings_sections_render() {
        let harness = harness("sections");
        for heading in ["识别", "声纹", "麦克风", "模型", "测试", "结果"] {
            assert!(
                harness.find(Role::Heading, heading).is_some(),
                "missing heading {heading}"
            );
        }
        assert!(harness.find(Role::Button, "开始听写").is_some());
        assert!(harness.find(Role::Button, "保存设置").is_some());
        assert!(harness.find(Role::Switch, "启用 VAD").is_some());
        assert!(harness.find(Role::ComboBox, "语言").is_some());
        assert!(harness.find(Role::Slider, "线程数").is_some());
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
        let mut harness = Harness::new(VoiceApp::new(home.clone()));
        harness.click(Role::Button, "保存设置");
        let path = settings_path(&home);
        assert!(path.is_file(), "expected {}", path.display());
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(text.contains("strictness"));
    }
}
