use super::*;
use std::time::Duration;

#[test]
fn encodes_spaces_and_keeps_slashes_when_asked() {
    assert_eq!(encode("a b"), "a%20b");
    assert!(resolve_url("owner/repo", "sub dir/file.onnx").ends_with("sub%20dir/file.onnx"));
}

#[test]
fn waits_longer_when_rate_limited() {
    assert_eq!(retry_delay(1, Some(429), None), Duration::from_secs(2));
    assert_eq!(retry_delay(2, Some(503), None), Duration::from_secs(2));
    assert_eq!(retry_delay(1, Some(429), Some(7)), Duration::from_secs(7));
    assert!(retryable_status(429));
}
