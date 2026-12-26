//! The level stage: one gain for a whole clip, then the limiter.

use super::energy;
use super::highpass::{HighPass, Limiter};
use super::params::{db_to_gain, Params, MIN_DB};

/// What the processing did.
#[derive(Debug, Clone, Copy)]
pub struct Report {
    /// The gain on the speech.
    pub gain_db: f64,
    /// The speech's level before the gain, its peaks' (99th percentile), and
    /// the noise floor; `MIN_DB` when no speech was heard.
    pub speech_db: f64,
    pub peak_db: f64,
    pub floor_db: f64,
    /// Samples the limiter turned down.
    pub limited: usize,
}

impl Default for Report {
    fn default() -> Self {
        Self {
            gain_db: 0.0,
            speech_db: MIN_DB,
            peak_db: MIN_DB,
            floor_db: MIN_DB,
            limited: 0,
        }
    }
}

/// The stages a whole clip goes through before a batch recognizer: the
/// high-pass filter, one gain from the speech it finds, and the limiter. A
/// whole clip gets one gain rather than a following one: the recognizer
/// hears it at once, so the gain can be measured on all of it and cannot
/// pump.
pub fn process_file(samples: &[f32], rate: u32, params: &Params) -> (Vec<f32>, Report) {
    let rate = Params::rate(rate);
    let mut high_pass = HighPass::new(rate, params.high_pass_hz);
    let filtered = high_pass.process(samples);
    let (out, report) = process_high_passed(&filtered, rate, params);
    (out, report)
}

/// The level stage alone (audio already high-passed): one gain measured over
/// the clip from its speech, then the limiter.
pub fn process_high_passed(samples: &[f32], rate: u32, params: &Params) -> (Vec<f32>, Report) {
    let rate = Params::rate(rate);
    if samples.is_empty() {
        return (Vec::new(), Report::default());
    }
    let analysis = energy::analyze(samples, rate);
    let mut report = Report {
        floor_db: analysis.floor_db,
        ..Report::default()
    };
    if analysis.speech {
        let (speech_db, peak_db) = energy::measure(samples, rate, &analysis);
        report.speech_db = speech_db;
        report.peak_db = peak_db;
    }
    report.gain_db = params.gain_for(report.speech_db, report.floor_db, report.peak_db);
    let gain = db_to_gain(report.gain_db);
    let mut limiter = Limiter::new(rate, params.ceiling_db, params.release_ms);
    let mut out = Vec::with_capacity(samples.len());
    for &sample in samples {
        out.push(limiter.step((sample as f64 * gain) as f32));
    }
    report.limited = limiter.limited;
    (out, report)
}
