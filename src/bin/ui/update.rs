use cpui::AppControl;
use cpui_desktop::Tray;

use super::{indicator, log_line, mic_icon, VoiceApp, APP_ID, WINDOW};

impl VoiceApp {
    pub(super) fn run_update(&mut self, app: &mut AppControl<'_>) {
        self.waker = Some(app.waker());
        self.ensure_heartbeat();
        self.refresh_heartbeat_pace();
        self.poll_events();
        self.poll_background();
        self.flush_pending_model_deletes();
        self.poll_auto_learn();
        self.sync_correction_window(app);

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
        self.poll_external_files();
        self.apply_runtime_settings();
        self.maybe_verify_unmarked();
        self.poll_enroll_recorder();
        self.maybe_idle_unload();
        self.maybe_warmup();

        self.poll_hotkey_events(app);

        if self.runtime.show_indicator {
            let opacity = indicator::pulse_opacity(self.settings.recording_indicator_opacity());
            if let Some(overlay) = &mut self.runtime.indicator {
                overlay.refresh(opacity);
            } else {
                self.runtime.indicator = indicator::Overlay::show(opacity);
                if self.runtime.indicator.is_none() {
                    log_line(&self.home, "indicator unavailable");
                }
                self.schedule_indicator_pulse();
            }
        } else if self.runtime.indicator.is_some() {
            self.runtime.indicator = None;
            self.stop_indicator_pulse();
        }

        if self.poll_tray_events(app) {
            return;
        }

        self.sync_tray_menu();
        self.refresh_heartbeat_pace();

        if self.tray.is_none() && app.windows().is_empty() {
            app.quit();
        }
    }
}
