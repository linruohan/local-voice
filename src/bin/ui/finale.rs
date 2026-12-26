use std::time::Instant;

use local_voice::insert;

use super::{log_line, typing, TypeCmd, VoiceApp, FIELD_WATCH};

impl VoiceApp {
    pub(super) fn apply_final(&mut self, text: String) {
        // Release clears `recording` immediately, while Final arrives after
        // tail capture and decoder flush. Only a cancelled utterance drops it.
        if self.runtime.discard_result {
            let _ = local_voice::mic::take_last_final_repaired();
            self.typing.live_draft.reset();
            self.runtime.partial.clear();
            return;
        }
        let committed = self.typing.live_draft.commit(&text);
        let repaired = local_voice::mic::take_last_final_repaired();
        if self.runtime.snippet_mode {
            self.runtime.snippet_mode = false;
            if let Some(body) = self.learn.snippets.expand(&committed) {
                if self.runtime.mic_source && self.settings.typing.type_at_cursor {
                    self.enqueue_type(TypeCmd::Commit(body.clone()));
                }
                self.status = "已插入模板".to_string();
            } else {
                self.status = "没有匹配的模板口令".to_string();
            }
        } else if self.runtime.redo_mode {
            self.runtime.redo_mode = false;
            if self.runtime.mic_source
                && self.settings.typing.type_at_cursor
                && !committed.is_empty()
                && self.can_replace_last()
            {
                self.enqueue_type(TypeCmd::Replace {
                    previous: self.runtime.last_typed.clone(),
                    next: committed.clone(),
                });
                self.runtime.last_typed = committed.clone();
                self.status = "已用重说结果替换上一段".to_string();
            } else {
                self.status = "重说未替换，上一段仍保留".to_string();
            }
        } else if self.runtime.mic_source
            && self.settings.typing.type_at_cursor
            && !committed.is_empty()
        {
            if insert::foreground_blocks_typing() {
                log_line(&self.home, "typing blocked: target window is elevated");
                self.status =
                    "目标窗口以管理员身份运行，请在托盘菜单选择「以管理员身份重启」".to_string();
            } else if self.typing.live_type_ok
                && insert::target_still_focused(self.typing.type_focus, self.typing.type_control)
                && local_voice::field::write_block(self.typing.type_control).is_none()
                && typing::native_watch_ok(&self.typing.type_native, self.typing.type_control)
                    .is_ok()
            {
                self.enqueue_type(TypeCmd::Commit(committed.clone()));
                self.runtime.last_typed = committed.clone();
                self.runtime.last_field = local_voice::field::snapshot_focus()
                    .filter(|snapshot| snapshot.native)
                    .map(|snapshot| snapshot.hwnd);
                if let Some(hwnd) = self.runtime.last_field {
                    if !repaired {
                        self.runtime.watch_arm = Some((Instant::now(), hwnd, committed.clone()));
                        self.schedule_field_watch();
                    }
                }
                self.runtime.post_final_hint = self.dictionary.find_tail_variant(&committed);
                self.runtime.post_final_until = self
                    .runtime
                    .post_final_hint
                    .as_ref()
                    .map(|_| Instant::now() + FIELD_WATCH);
                if let Some((wrong, right)) = &self.runtime.post_final_hint {
                    self.status =
                        if self.settings.learn.correction_shortcut && self.dictionary.auto_learn {
                            format!("定稿里有「{wrong}」，可按 Ctrl+Alt+F8 改成 {right}")
                        } else {
                            format!("定稿里有「{wrong}」，可改成 {right}")
                        };
                }
            } else if self.typing.live_type_ok {
                self.typing.live_type_ok = false;
                self.status = if let Some(reason) =
                    local_voice::field::write_block(self.typing.type_control)
                {
                    reason.to_string()
                } else if let Err(reason) =
                    typing::native_watch_ok(&self.typing.type_native, self.typing.type_control)
                {
                    reason.to_string()
                } else {
                    "焦点已离开或读不到，停止上屏".to_string()
                };
            }
        } else if self.runtime.mic_source && self.settings.typing.type_at_cursor {
            self.enqueue_type(TypeCmd::Commit(String::new()));
        }
        self.record_final(&text, &committed);
        self.runtime.partial.clear();
    }
}
