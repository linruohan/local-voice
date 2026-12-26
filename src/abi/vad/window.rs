pub(in crate::abi) fn take_full_windows(
    pending: &mut Vec<f32>,
    window: usize,
    mut on_window: impl FnMut(&[f32]),
) {
    if window == 0 {
        pending.clear();
        return;
    }
    let mut offset = 0;
    while offset + window <= pending.len() {
        on_window(&pending[offset..offset + window]);
        offset += window;
    }
    if offset > 0 {
        pending.drain(..offset);
    }
}

pub(in crate::abi) fn pad_window(pending: &mut Vec<f32>, window: usize) -> bool {
    if pending.is_empty() || window == 0 {
        pending.clear();
        return false;
    }
    pending.resize(window, 0.0);
    true
}
