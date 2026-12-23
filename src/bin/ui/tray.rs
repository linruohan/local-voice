use cpui::{AppControl, Options};
use cpui_desktop::{TrayItem, TrayMenu};
use local_voice::insert;

use super::{VoiceApp, MENU_OPEN, MENU_QUIT, MENU_RESTART_ELEVATED, WINDOW};

impl VoiceApp {
    pub(super) fn menu(&self) -> TrayMenu {
        let menu = TrayMenu::new().item(TrayItem::new(MENU_OPEN, "打开设置"));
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
        if self.tray_recording == Some(self.recording) {
            return;
        }
        tray.set_menu(&self.menu());
        self.tray_recording = Some(self.recording);
    }

    pub(super) fn open_settings(&self, app: &mut AppControl<'_>) {
        app.open_window(
            WINDOW,
            Options::new("本地语音输入")
                .app_id(super::APP_ID)
                .size(920, 660)
                .min_size(760, 520)
                .icon(super::mic_icon()),
        );
    }
}
