use cpui::AppControl;
use cpui_desktop::TrayEvent;
use local_voice::insert;

use super::{
    VoiceApp, MENU_CANCEL, MENU_MODE, MENU_OPEN, MENU_OPEN_HOME, MENU_PAUSE, MENU_QUIT,
    MENU_RESTART_ELEVATED,
};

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
