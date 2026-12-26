use super::Settings;

impl Settings {
    pub fn clamp(&mut self) {
        self.clamp_recognition();
        self.clamp_keys();
        self.clamp_typing();
    }

    fn clamp_recognition(&mut self) {
        // SenseVoice small int8 gains little beyond 4 threads; keep the
        // settings file, the UI slider and default_threads() consistent.
        self.engine.threads = self.engine.threads.clamp(1, 4);
        if !matches!(
            self.engine.strictness.as_str(),
            "relaxed" | "standard" | "strict"
        ) {
            self.engine.strictness = "standard".to_string();
        }
        if self.engine.idle_unload_seconds > 0 {
            self.engine.idle_unload_seconds = self.engine.idle_unload_seconds.clamp(30, 3_600);
        }
        if !matches!(self.polish.number_style.as_str(), "off" | "arabic" | "math") {
            self.polish.number_style = "math".to_string();
        }
        if !matches!(
            self.polish.join_letters.as_str(),
            "off" | "known" | "always"
        ) {
            self.polish.join_letters = "known".to_string();
        }
        self.engine.hotword_score = self.engine.hotword_score.clamp(0.1, 5.0);
        if !matches!(self.engine.asr_mode.as_str(), "streaming" | "offline") {
            self.engine.asr_mode = "streaming".to_string();
        }
    }

    fn clamp_keys(&mut self) {
        if self.keys.toggle_silence_ms > 0 {
            self.keys.toggle_silence_ms = self.keys.toggle_silence_ms.clamp(800, 10_000);
        }
        if self.keys.preroll_ms > 0 {
            self.keys.preroll_ms = self.keys.preroll_ms.clamp(100, 1_000);
        }
        if self.keys.short_hold_ms > 0 {
            self.keys.short_hold_ms = self.keys.short_hold_ms.clamp(400, 5_000);
        }
        if self.keys.tail_grace_ms > 0 {
            self.keys.tail_grace_ms = self.keys.tail_grace_ms.clamp(200, 5_000);
        }
    }

    fn clamp_typing(&mut self) {
        self.typing.recording_indicator_opacity =
            self.typing.recording_indicator_opacity.clamp(0.30, 1.00);
    }
}
