use cpui::AppControl;
use local_voice::hotkey::HoldEvent;

use super::{VoiceApp, WordAction};

impl VoiceApp {
    pub(super) fn poll_hotkey_events(&mut self, app: &mut AppControl<'_>) {
        if let Some(receiver) = &self.runtime.hotkey_events {
            let mut held = Vec::new();
            while let Ok(event) = receiver.try_recv() {
                held.push(event);
            }
            let toggling = self.settings.toggle_like();
            for event in held {
                match event {
                    HoldEvent::Down => {
                        if toggling {
                            let running = self
                                .runtime
                                .session
                                .as_ref()
                                .map(|session| session.is_recording())
                                .unwrap_or(false);
                            if running {
                                self.release();
                            } else {
                                self.runtime.redo_mode = false;
                                self.runtime.snippet_mode = false;
                                self.press();
                            }
                        } else {
                            self.runtime.redo_mode = false;
                            self.runtime.snippet_mode = false;
                            self.press();
                        }
                    }
                    HoldEvent::Up => {
                        if !toggling {
                            self.release();
                        }
                    }
                    HoldEvent::RedoDown => {
                        if toggling {
                            self.status = "重说请用按住说话".to_string();
                        } else {
                            self.press_redo();
                        }
                    }
                    HoldEvent::RedoUp => {
                        if !toggling {
                            self.release();
                        }
                    }
                    HoldEvent::Correct => self.begin_correction(app),
                    HoldEvent::SnippetDown => {
                        if toggling {
                            let running = self
                                .runtime
                                .session
                                .as_ref()
                                .map(|session| session.is_recording())
                                .unwrap_or(false);
                            if running {
                                self.release();
                            } else {
                                self.press_snippet();
                            }
                        } else {
                            self.press_snippet();
                        }
                    }
                    HoldEvent::SnippetUp => {
                        if !toggling {
                            self.release();
                        }
                    }
                    HoldEvent::RememberWord => self.apply_word_shortcut(WordAction::Remember),
                    HoldEvent::TempWord => self.apply_word_shortcut(WordAction::Temporary),
                    HoldEvent::ForgetWord => self.apply_word_shortcut(WordAction::Forget),
                    HoldEvent::CorrectLast => self.correct_last_sentence(),
                }
            }
        }
    }
}
