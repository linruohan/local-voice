use cpui::{AppControl, Options};
use cpui_desktop::{TrayItem, TrayMenu};
use local_voice::insert;

use super::{
    VoiceApp, MENU_CANCEL, MENU_MODE, MENU_OPEN, MENU_OPEN_HOME, MENU_PAUSE, MENU_QUIT,
    MENU_RESTART_ELEVATED, WINDOW,
};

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
