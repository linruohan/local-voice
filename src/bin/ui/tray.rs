// ---- tray ----
use super::*;

use cpui::{AppControl, Options};
use cpui_desktop::{TrayItem, TrayMenu};
use local_voice::insert;

impl VoiceApp {
    pub(super) fn tray_tooltip_text(&self) -> &str {
        if self.status.is_empty() {
            "本地语音输入"
        } else {
            self.status.as_str()
        }
    }

    pub(super) fn menu(&self) -> TrayMenu {
        let pause_label = if self.runtime.paused {
            "继续听写"
        } else {
            "暂停听写"
        };
        let listening = self.runtime.recording
            || self.status.contains("补录尾音")
            || self.runtime.discard_result;
        let mode_label = if self.settings.keys.trigger_mode == "toggle" {
            "改为按住说话"
        } else {
            "改为按一下开关"
        };
        let mut menu = TrayMenu::new().item(TrayItem::new(MENU_OPEN, "打开设置"));
        if listening {
            menu = menu.item(TrayItem::new(MENU_CANCEL, "取消听写"));
        } else {
            menu = menu.item(TrayItem::new(MENU_MODE, mode_label));
        }
        menu = menu
            .item(TrayItem::new(MENU_OPEN_HOME, "打开数据目录"))
            .item(TrayItem::new(MENU_PAUSE, pause_label));
        let menu = if insert::is_elevated() {
            menu
        } else {
            menu.item(TrayItem::new(MENU_RESTART_ELEVATED, "以管理员身份重启"))
        };
        menu.separator().item(TrayItem::new(MENU_QUIT, "退出"))
    }

    pub(super) fn sync_tray_menu(&mut self) {
        let Some(tray) = &self.tray else {
            return;
        };
        let listening = self.runtime.recording
            || self.status.contains("补录尾音")
            || self.runtime.discard_result;
        let mode = self.settings.keys.trigger_mode.clone();
        let tooltip = self.tray_tooltip_text().to_string();
        if self.tray_recording == Some(listening)
            && self.tray_paused == Some(self.runtime.paused)
            && self.tray_tooltip.as_deref() == Some(tooltip.as_str())
            && self.tray_mode.as_deref() == Some(mode.as_str())
        {
            return;
        }
        tray.set_menu(&self.menu());
        tray.set_icon(&super::mic_icon(listening));
        tray.set_tooltip(&tooltip);
        self.tray_recording = Some(listening);
        self.tray_paused = Some(self.runtime.paused);
        self.tray_tooltip = Some(tooltip);
        self.tray_mode = Some(mode);
    }

    pub(super) fn open_home_folder(&self) {
        let _ = std::process::Command::new("explorer")
            .arg(&self.home)
            .spawn();
    }

    pub(super) fn open_settings(&self, app: &mut AppControl<'_>) {
        app.open_window(
            WINDOW,
            Options::new("本地语音输入")
                .app_id(super::APP_ID)
                .size(920, 660)
                .min_size(760, 520)
                .icon(super::mic_icon(false)),
        );
    }

    pub(super) fn open_correction(&self, app: &mut AppControl<'_>) {
        app.open_window(
            super::correction_id(),
            Options::new("选区纠错")
                .size(440, 280)
                .resizable(false)
                .always_on_top(true)
                .focused(true)
                .skip_taskbar(true)
                .icon(super::mic_icon(false)),
        );
    }

    pub(super) fn sync_correction_window(&self, app: &mut AppControl<'_>) {
        let open = app.windows().contains(&super::correction_id());
        if self.learn.correction.is_some() {
            if !open {
                self.open_correction(app);
            }
        } else if open {
            app.close_window(super::correction_id());
        }
    }
}

// ---- update_tray ----
use cpui_desktop::TrayEvent;

impl VoiceApp {
    pub(super) fn poll_tray_events(&mut self, app: &mut AppControl<'_>) -> bool {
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
                TrayEvent::Menu(id) if id == MENU_PAUSE => self.set_paused(!self.runtime.paused),
                TrayEvent::Menu(id) if id == MENU_RESTART_ELEVATED => {
                    self.stop_live_capture();
                    // Let go of the single-instance claim first so the
                    // elevated relaunch can take over.
                    self.instance = None;
                    match insert::restart_elevated() {
                        Ok(()) => {
                            app.quit();
                            return true;
                        }
                        Err(error) => self.status = format!("{error}"),
                    }
                }
                TrayEvent::Menu(id) if id == MENU_QUIT => {
                    self.stop_live_capture();
                    app.quit();
                    return true;
                }
                _ => {}
            }
        }

        false
    }
}
