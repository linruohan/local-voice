use std::sync::{Arc, Mutex};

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
