use std::io::ErrorKind;
use std::time::Duration;

pub(super) const DOWNLOAD_ATTEMPTS: u32 = 4;

pub(in crate::models) fn retryable_status(code: u16) -> bool {
    crate::hf::retryable_status(code)
}

pub(in crate::models) fn retryable_io(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::UnexpectedEof
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::TimedOut
            | ErrorKind::Interrupted
            | ErrorKind::WouldBlock
            | ErrorKind::BrokenPipe
            | ErrorKind::NotConnected
    )
}

pub(super) fn is_retryable(error: &anyhow::Error) -> bool {
    for cause in error.chain() {
        if let Some(ureq_error) = cause.downcast_ref::<ureq::Error>() {
            return match ureq_error {
                ureq::Error::Status(code, _) => retryable_status(*code),
                ureq::Error::Transport(_) => true,
            };
        }
        if let Some(io_error) = cause.downcast_ref::<std::io::Error>() {
            return retryable_io(io_error.kind());
        }
    }
    false
}

pub(super) fn retry_delay(attempt: u32, error: &anyhow::Error) -> Duration {
    let mut status = None;
    let mut retry_after = None;
    for cause in error.chain() {
        if let Some(ureq_error) = cause.downcast_ref::<ureq::Error>() {
            status = match ureq_error {
                ureq::Error::Status(code, _) => Some(*code),
                ureq::Error::Transport(_) => None,
            };
            retry_after = crate::hf::retry_after_seconds(ureq_error);
            break;
        }
    }
    crate::hf::retry_delay(attempt, status, retry_after)
}
