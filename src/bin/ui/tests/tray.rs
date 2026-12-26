use super::super::*;
use super::harness;

#[test]
fn tray_tooltip_matches_the_status_bar() {
    let mut harness = harness("tray-tip");
    assert_eq!(harness.app.tray_tooltip_text(), harness.app.status);
    harness.app.status = "正在听…".to_string();
    assert_eq!(harness.app.tray_tooltip_text(), "正在听…");
    harness.app.set_job(BackgroundJob::Capture);
    assert!(harness.app.capturing());
    harness.app.cancel_key_capture();
    assert!(!harness.app.capturing());
    assert_eq!(harness.app.jobs.job, BackgroundJob::Idle);
}

#[test]
fn tray_and_app_icon_is_ringless_black_red_and_doubled() {
    let idle = mic_icon(false);
    let listening = mic_icon(true);
    assert_eq!(idle.size(), (82, 82));
    assert_eq!(listening.size(), (82, 82));
    let rgba = idle.rgba();
    assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
    let center = ((41 * 82 + 41) * 4) as usize;
    assert!(rgba[center + 3] > 200, "microphone body should stay opaque");
    assert_eq!(&rgba[center..center + 3], &[122, 14, 28]);
    let outside = ((4 * 82 + 4) * 4) as usize;
    assert_eq!(rgba[outside + 3], 0, "circular border should be gone");
    let live = listening.rgba();
    assert_eq!(&live[center..center + 3], &[176, 24, 40]);
}
