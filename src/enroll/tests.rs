use super::*;

#[test]
fn max_clip_seconds_is_sane() {
    const { assert!(MAX_CLIP_SECONDS >= 10.0) };
}

#[test]
fn devices_list_does_not_panic() {
    let _ = input_devices();
}

#[test]
fn devices_list_is_safe_from_several_threads() {
    let handles: Vec<_> = (0..8).map(|_| std::thread::spawn(input_devices)).collect();
    for handle in handles {
        let _ = handle.join().expect("device enumeration thread");
    }
}
