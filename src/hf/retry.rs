use std::time::Duration;

pub(crate) fn retryable_status(code: u16) -> bool {
    matches!(code, 408 | 425 | 429 | 500 | 502 | 503 | 504)
}

pub(crate) fn retry_after_seconds(error: &ureq::Error) -> Option<u64> {
    match error {
        ureq::Error::Status(_, response) => response
            .header("Retry-After")
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|seconds| *seconds > 0),
        ureq::Error::Transport(_) => None,
    }
}

pub(crate) fn retry_delay(attempt: u32, status: Option<u16>, retry_after: Option<u64>) -> Duration {
    if let Some(seconds) = retry_after {
        return Duration::from_secs(seconds.clamp(1, 60));
    }
    let base = if status == Some(429) { 2 } else { 1 };
    Duration::from_secs((base << (attempt.saturating_sub(1))).min(30))
}
