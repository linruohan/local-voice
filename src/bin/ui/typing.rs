// ---- typing ----
use super::*;

use local_voice::insert;

impl VoiceApp {
    pub(super) fn bump_type_generation(&self) {
        self.typing
            .type_generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub(super) fn type_live(&mut self, text: &str) {
        if insert::foreground_blocks_typing() {
            self.typing.live_type_ok = false;
            return;
        }
        if !insert::target_focused_now(self.typing.type_focus, self.typing.type_control) {
            // A one-shot miss is retried on the typing thread. Only give up
            // here when the captured handles themselves are unreadable.
            if self.typing.type_focus == 0 || self.typing.type_control == 0 {
                self.typing.live_type_ok = false;
                self.status = "焦点读不到，停止上屏".to_string();
                return;
            }
        }
        self.enqueue_type(TypeCmd::Live(text.to_string()));
    }
}

// ---- typing_thread ----
use std::sync::mpsc;

impl VoiceApp {
    pub(super) fn enqueue_type(&mut self, command: TypeCmd) {
        if self.typing.type_tx.is_none() {
            let (text_tx, text_rx) = mpsc::channel::<TypeJob>();
            let (result_tx, result_rx) = mpsc::channel();
            let waker = self.waker.clone();
            let target = Arc::clone(&self.typing.type_target);
            let native = Arc::clone(&self.typing.type_native);
            let generation = Arc::clone(&self.typing.type_generation);
            std::thread::spawn(move || {
                let mut typed = String::new();
                while let Ok(job) = text_rx.recv() {
                    if job.generation != generation.load(std::sync::atomic::Ordering::Relaxed) {
                        let _ = result_tx.send(Ok(()));
                        continue;
                    }
                    let result = match job.command {
                        TypeCmd::Reset => {
                            typed.clear();
                            Ok(())
                        }
                        TypeCmd::Live(text) => {
                            let previous = typed.clone();
                            let outcome =
                                type_if_focused(&target, &native, &previous, &text, |snapshot| {
                                    write_typed(control_of(&target), &previous, &text, snapshot)
                                })
                                .map_err(|error| format!("{error:#}"));
                            if outcome.is_ok() {
                                typed = text;
                            }
                            outcome
                        }
                        TypeCmd::Commit(text) => {
                            let previous = typed.clone();
                            let outcome =
                                type_if_focused(&target, &native, &previous, &text, |snapshot| {
                                    write_typed(control_of(&target), &previous, &text, snapshot)
                                })
                                .map_err(|error| format!("{error:#}"));
                            typed.clear();
                            outcome
                        }
                        TypeCmd::Replace { previous, next } => {
                            let outcome =
                                type_if_focused(&target, &native, &previous, &next, |snapshot| {
                                    write_typed(control_of(&target), &previous, &next, snapshot)
                                })
                                .map_err(|error| format!("{error:#}"));
                            typed.clear();
                            outcome
                        }
                    };
                    let _ = result_tx.send(result);
                    if let Some(waker) = &waker {
                        waker.wake();
                    }
                }
            });
            self.typing.type_tx = Some(text_tx);
            self.typing.type_rx = Some(result_rx);
        }
        if let Some(sender) = &self.typing.type_tx {
            let job = TypeJob {
                generation: self
                    .typing
                    .type_generation
                    .load(std::sync::atomic::Ordering::Relaxed),
                command,
            };
            if sender.send(job).is_err() {
                self.typing.type_tx = None;
                self.typing.type_rx = None;
                self.status = "无法输入到光标：输入线程已退出".to_string();
            }
        }
    }
}

// ---- typewrite ----
use std::sync::{Arc, Mutex};

pub(crate) fn control_of(
    target: &Arc<(
        std::sync::atomic::AtomicIsize,
        std::sync::atomic::AtomicIsize,
    )>,
) -> isize {
    target.1.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn write_typed(
    control: isize,
    previous: &str,
    next: &str,
    snapshot: Option<&local_voice::field::FieldSnapshot>,
) -> anyhow::Result<()> {
    if let Some(snapshot) = snapshot {
        return local_voice::field::replace_native_typed_from(snapshot, previous, next);
    }
    if local_voice::field::is_native_control(control)
        && local_voice::field::replace_native_typed(control, previous, next).is_ok()
    {
        return Ok(());
    }
    insert::replace_typed(previous, next)
}

pub(crate) fn type_if_focused(
    target: &Arc<(
        std::sync::atomic::AtomicIsize,
        std::sync::atomic::AtomicIsize,
    )>,
    native: &Arc<Mutex<Option<(isize, String)>>>,
    previous: &str,
    next: &str,
    write: impl FnOnce(Option<&local_voice::field::FieldSnapshot>) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let window = target.0.load(std::sync::atomic::Ordering::Relaxed);
    let control = target.1.load(std::sync::atomic::Ordering::Relaxed);
    if !insert::target_still_focused(window, control) {
        anyhow::bail!("焦点已离开或读不到，已停止上屏");
    }
    if let Some(reason) = local_voice::field::write_block(control) {
        anyhow::bail!("{reason}");
    }
    let prepared = native_prepare_write(native, control, previous, next)?;
    write(prepared.as_ref().map(|item| &item.snapshot))?;
    if !insert::target_still_focused(window, control) {
        anyhow::bail!("焦点已离开或读不到，已停止上屏");
    }
    if let Some(prepared) = prepared {
        local_voice::field::verify_native_write(control, &prepared.expected, prepared.caret)
            .map_err(|reason| anyhow::anyhow!("{reason}"))?;
        let mut guard = native
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((hwnd, current)) = guard.as_mut() {
            if *hwnd == control {
                *current = prepared.expected;
            }
        }
    } else {
        refresh_native_watch(native, control);
    }
    Ok(())
}

// ---- typewrite_native ----

pub(crate) struct NativeWrite {
    pub(crate) snapshot: local_voice::field::FieldSnapshot,
    pub(crate) expected: String,
    pub(crate) caret: usize,
}

/// One native read covers the watch check and the expected post-write text.
pub(crate) fn native_prepare_write(
    native: &Arc<Mutex<Option<(isize, String)>>>,
    control: isize,
    previous: &str,
    next: &str,
) -> anyhow::Result<Option<NativeWrite>> {
    let watched = native
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(|(hwnd, text)| (*hwnd == control).then(|| text.clone()));
    let Some(watched) = watched else {
        return Ok(None);
    };
    let Some(snapshot) = local_voice::field::snapshot_hwnd(control)
        .filter(|snapshot| snapshot.native && snapshot.hwnd == control)
    else {
        anyhow::bail!("原文读不到，已停止上屏");
    };
    local_voice::field::native_document_matches(&watched, Some(&snapshot.text))
        .map_err(|reason| anyhow::anyhow!("{reason}"))?;
    let expected =
        local_voice::field::expected_after_typed(&snapshot.text, snapshot.sel_end, previous, next)
            .ok_or_else(|| anyhow::anyhow!("原文已改动，已停止上屏"))?;
    let caret = local_voice::field::expected_caret_after_typed(
        &snapshot.text,
        snapshot.sel_end,
        previous,
        next,
    )
    .ok_or_else(|| anyhow::anyhow!("原文已改动，已停止上屏"))?;
    Ok(Some(NativeWrite {
        snapshot,
        expected,
        caret,
    }))
}

pub(crate) fn native_watch_ok(
    native: &Arc<Mutex<Option<(isize, String)>>>,
    control: isize,
) -> Result<(), &'static str> {
    let guard = native
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some((hwnd, expected)) = guard.as_ref() else {
        return Ok(());
    };
    if *hwnd != control {
        return Ok(());
    }
    local_voice::field::native_document_matches(
        expected,
        local_voice::field::native_text(control).as_deref(),
    )
}

pub(crate) fn refresh_native_watch(native: &Arc<Mutex<Option<(isize, String)>>>, control: isize) {
    let mut guard = native
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some((hwnd, expected)) = guard.as_mut() else {
        return;
    };
    if *hwnd != control {
        return;
    }
    if let Some(text) = local_voice::field::native_text(control) {
        *expected = text;
    }
}
