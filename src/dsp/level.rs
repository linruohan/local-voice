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

/// Reusable scratch buffers for [`process_file_with_scratch`]: the filtered
/// copy, the output copy and the energy analysis buffers. Kept across clips
/// so a dictation session does not reallocate them for every segment.
#[derive(Default)]
pub struct Scratch {
    filtered: Vec<f32>,
    output: Vec<f32>,
    energy: energy::EnergyScratch,
}

impl Scratch {
    /// The processed output written by [`process_file_with_scratch`].
    pub fn cleaned(&self) -> &[f32] {
        &self.output
    }
}

/// The stages a whole clip goes through before a batch recognizer: the
/// high-pass filter, one gain from the speech it finds, and the limiter. A
/// whole clip gets one gain rather than a following one: the recognizer
/// hears it at once, so the gain can be measured on all of it and cannot
/// pump.
pub fn process_file(samples: &[f32], rate: u32, params: &Params) -> (Vec<f32>, Report) {
    let mut scratch = Scratch::default();
    let report = process_file_with_scratch(samples, rate, params, &mut scratch);
    (std::mem::take(&mut scratch.output), report)
}

/// Same as [`process_file`], reusing the buffers in `scratch`; the result is
/// read back with [`Scratch::cleaned`].
pub fn process_file_with_scratch(
    samples: &[f32],
    rate: u32,
    params: &Params,
    scratch: &mut Scratch,
) -> Report {
    let rate = Params::rate(rate);
    let mut high_pass = HighPass::new(rate, params.high_pass_hz);
    let Scratch {
        filtered,
        output,
        energy,
    } = scratch;
    high_pass.process_into(samples, filtered);
    process_high_passed_into(filtered, rate, params, output, energy)
}

/// The level stage alone (audio already high-passed): one gain measured over
/// the clip from its speech, then the limiter.
pub fn process_high_passed(samples: &[f32], rate: u32, params: &Params) -> (Vec<f32>, Report) {
    let mut out = Vec::new();
    let mut energy = energy::EnergyScratch::default();
    let report = process_high_passed_into(samples, rate, params, &mut out, &mut energy);
    (out, report)
}

fn process_high_passed_into(
    samples: &[f32],
    rate: u32,
    params: &Params,
    out: &mut Vec<f32>,
    scratch: &mut energy::EnergyScratch,
) -> Report {
    let rate = Params::rate(rate);
    out.clear();
    if samples.is_empty() {
        return Report::default();
    }
    let analysis = energy::analyze_with(samples, rate, scratch);
    let mut report = Report {
        floor_db: analysis.floor_db,
        ..Report::default()
    };
    if analysis.speech {
        let (speech_db, peak_db) =
            energy::measure_with(samples, rate, &analysis, &mut scratch.peaks);
        report.speech_db = speech_db;
        report.peak_db = peak_db;
    }
    report.gain_db = params.gain_for(report.speech_db, report.floor_db, report.peak_db);
    let gain = db_to_gain(report.gain_db);
    let mut limiter = Limiter::new(rate, params.ceiling_db, params.release_ms);
    out.reserve(samples.len());
    for &sample in samples {
        out.push(limiter.step((sample as f64 * gain) as f32));
    }
    report.limited = limiter.limited;
    report
}
