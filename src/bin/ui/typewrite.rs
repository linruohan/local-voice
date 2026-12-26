use std::sync::{Arc, Mutex};

use local_voice::insert;

use super::typewrite_native::{native_prepare_write, refresh_native_watch};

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
