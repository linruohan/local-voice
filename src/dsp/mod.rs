//! Sound processing before recognition: a 4th-order Butterworth high-pass
//! filter at 80 Hz, a speech level stage that lifts quiet voices toward
//! −23 dBFS, and a −1 dBFS peak limiter.
//!
//! The numbers are the ones the Voxt app tuned and measured (its
//! `internal/dsp`): the filter takes 50/100 Hz hum out of the noise floor,
//! the level stage brings a quiet voice up by at most +12 dB without lifting
//! the noise floor over −50 dBFS, and the limiter keeps every sample at or
//! under the ceiling. The raw microphone audio is not changed; only the copy
//! that goes to the recognizer is processed.

mod energy;
mod highpass;
mod level;
mod params;

pub use energy::{analyze, measure, Analysis, Segment};
pub use highpass::{HighPass, Limiter};
pub use level::{process_file, process_file_with_scratch, process_high_passed, Report, Scratch};
pub use params::{db_to_gain, Params, DEFAULT_RATE, MIN_DB};

#[cfg(test)]
mod tests;
