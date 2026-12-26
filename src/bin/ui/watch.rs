use std::time::Instant;

use super::{summarize_changes, FieldWatch, VoiceApp, FIELD_SETTLE, FIELD_WATCH};

impl VoiceApp {
    fn field_composing(hwnd: isize) -> bool {
        local_voice::field::ime_composing(hwnd).unwrap_or(true)
    }

    pub(super) fn poll_field_edit(&mut self) {
        if let Some((armed_at, hwnd, spoken)) = self.runtime.watch_arm.clone() {
            if Self::field_composing(hwnd) {
                return;
            }
            if armed_at.elapsed() >= FIELD_SETTLE {
                self.runtime.watch_arm = None;
                if let Some(before) = local_voice::field::native_text(hwnd) {
                    if let Some(print) = local_voice::field::SpanPrint::capture(&before, &spoken) {
                        self.runtime.field_watch = Some(FieldWatch {
                            until: Instant::now() + FIELD_WATCH,
                            hwnd,
                            before,
                            spoken,
                            print,
                            stable: local_voice::field::StableEdit::default(),
                        });
                    } else {
                        self.stop_field_watch_pulse();
                    }
                } else {
                    self.stop_field_watch_pulse();
                }
            }
        }
        let Some(watch) = self.runtime.field_watch.as_mut() else {
            return;
        };
        if Instant::now() >= watch.until {
            self.runtime.field_watch = None;
            self.stop_field_watch_pulse();
            return;
        }
        if Self::field_composing(watch.hwnd) {
            watch.stable = local_voice::field::StableEdit::default();
            return;
        }
        let Some(after) = local_voice::field::native_text(watch.hwnd) else {
            self.runtime.field_watch = None;
            self.stop_field_watch_pulse();
            return;
        };
        if !watch.stable.ready(&watch.before, &after, Instant::now()) {
            return;
        }
        let spoken = watch.spoken.clone();
        let Some(edited) = watch.print.extract(&after) else {
            watch.stable = local_voice::field::StableEdit::default();
            return;
        };
        self.runtime.field_watch = None;
        self.stop_field_watch_pulse();
        let app = local_voice::field::foreground_app();
        if !self.learning_allowed(&app) {
            return;
        }
        let outcome = self
            .dictionary
            .learn_hotword_evidence_in(&spoken, &edited, &app);
        self.record_eval_cases(&outcome);
        if !outcome.applied.is_empty() || !outcome.pending.is_empty() || !outcome.undone.is_empty()
        {
            self.save_dictionary();
        }
        if !outcome.undone.is_empty() {
            self.status = format!("已撤销 {}", summarize_changes(&outcome.undone));
        } else if !outcome.applied.is_empty() {
            self.status = format!("已确认并生效 {}", summarize_changes(&outcome.applied));
        } else {
            self.status = "已记下这次改字的热词证据".to_string();
        }
    }
}
