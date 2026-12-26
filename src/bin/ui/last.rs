use std::time::Instant;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn correct_last_sentence(&mut self) {
        if !self.settings.learn.correction_shortcut || !self.dictionary.auto_learn {
            return;
        }
        if self.runtime.recording || self.capturing() {
            self.status = "听写或改键进行中，先结束再纠正上一句".to_string();
            return;
        }
        if self
            .runtime
            .post_final_until
            .is_none_or(|until| Instant::now() >= until)
        {
            self.runtime.post_final_hint = None;
            self.runtime.post_final_until = None;
            self.status = "上一句纠正已过期".to_string();
            return;
        }
        let Some((wrong, right)) = self.runtime.post_final_hint.clone() else {
            self.status = "上一句没有可纠正的候选".to_string();
            return;
        };
        let Some(hwnd) = self.runtime.last_field else {
            self.status = "上一句不在可核对的原生输入框里".to_string();
            return;
        };
        let Some(snapshot) = local_voice::field::snapshot_hwnd(hwnd).filter(|item| item.native)
        else {
            self.status = "原文读不到，未纠正上一句".to_string();
            return;
        };
        let expected = self
            .typing
            .type_native
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .filter(|(known, _)| *known == hwnd)
            .map(|(_, text)| text.clone());
        if expected.as_deref() != Some(snapshot.text.as_str()) {
            self.status = "原文已改动，未纠正上一句".to_string();
            return;
        }
        if snapshot.text.matches(&self.runtime.last_typed).count() != 1
            || self.runtime.last_typed.matches(&wrong).count() != 1
        {
            self.status = "上一句对不上，未纠正".to_string();
            return;
        }
        let Some(at) = snapshot.text.find(&self.runtime.last_typed) else {
            self.status = "上一句对不上，未纠正".to_string();
            return;
        };
        let Some(inner) = self.runtime.last_typed.find(&wrong) else {
            self.status = "上一句对不上，未纠正".to_string();
            return;
        };
        let start = snapshot.text[..at + inner].encode_utf16().count();
        let end = start + wrong.encode_utf16().count();
        match local_voice::field::replace_native_selection(hwnd, start, end, &right) {
            Ok(()) => {
                self.runtime.last_typed = self.runtime.last_typed.replacen(&wrong, &right, 1);
                if let Some((_, text)) = self
                    .typing
                    .type_native
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .as_mut()
                {
                    *text = snapshot.text.replacen(&wrong, &right, 1);
                }
                self.runtime.post_final_hint = None;
                self.runtime.post_final_until = None;
                self.status = format!("已把上一句的「{wrong}」改成 {right}");
            }
            Err(error) => self.status = format!("纠正上一句失败：{error}"),
        }
    }
}
