use cpui::{AppControl, Options};
use cpui_desktop::{TrayItem, TrayMenu};
use local_voice::insert;

use super::{
    VoiceApp, MENU_FIELD_CANDIDATE, MENU_OPEN, MENU_PAUSE, MENU_QUIT, MENU_RESTART_ELEVATED, WINDOW,
};

impl VoiceApp {
    pub(super) fn menu(&self) -> TrayMenu {
        let pause_label = if self.paused {
            "继续听写"
        } else {
            "暂停听写"
        };
        let mut menu = TrayMenu::new()
            .item(TrayItem::new(MENU_OPEN, "打开设置"))
            .item(TrayItem::new(MENU_PAUSE, pause_label));
        if self.field_candidate.is_some() {
            menu = menu.item(TrayItem::new(MENU_FIELD_CANDIDATE, "查看这次改字候选"));
        }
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
        let has_candidate = self.field_candidate.is_some();
        let listening = self.recording || self.status.contains("补录尾音");
        let tooltip = if self.paused {
            "本地语音输入（已暂停）"
        } else if self.status.contains("补录尾音") {
            "松手太快，正在补录尾音"
        } else if self.recording && self.redo_mode {
            "正在重说"
        } else if self.recording && self.snippet_mode {
            "正在听取模板口令"
        } else if self.recording {
            "正在听写"
        } else {
            "本地语音输入"
        };
        if self.tray_recording == Some(listening)
            && self.tray_paused == Some(self.paused)
            && self.tray_candidate == Some(has_candidate)
            && self.tray_tooltip.as_deref() == Some(tooltip)
        {
            return;
        }
        tray.set_menu(&self.menu());
        tray.set_icon(&super::mic_icon(listening));
        tray.set_tooltip(tooltip);
        self.tray_recording = Some(listening);
        self.tray_paused = Some(self.paused);
        self.tray_candidate = Some(has_candidate);
        self.tray_tooltip = Some(tooltip.to_string());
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
}
