//! A small energy voice activity analysis over a whole clip (PCM in
//! [-1, 1] samples), ported from Voxt's `internal/vad` `Analyze`. It is only
//! used to measure where the speech is for the level stage: the live
//! segmentation of the app stays with the Silero model.

use super::params::MIN_DB;

/// Analysis frame: 20 ms.
pub const FRAME_MS: usize = 20;
/// Speech starts this far above the noise floor.
pub const ONSET_DB: f64 = 10.0;
/// …and lasts while frames stay this far above it (hysteresis).
pub const OFFSET_DB: f64 = 6.0;
/// Frames quieter than this (dBFS) are never speech.
pub const MIN_LEVEL_DB: f64 = -60.0;
/// Consecutive time above the onset threshold to start speech (rejects clicks).
pub const ONSET_MS: usize = 60;
/// Time below the offset threshold before speech ends.
pub const HANGOVER_MS: usize = 300;
/// The noise floor before any frame.
pub const INIT_FLOOR_DB: f64 = -50.0;

const DIGITAL_SILENCE_DB: f64 = -96.0; // under one bit of dither
const RISE_TAU_MS: f64 = 750.0; // the noise floor's time constant going up
const FALL_RATE: f64 = 0.5; // and the share of the way down it goes per frame
const FLOOR_PERCENTILE: f64 = 0.10; // Analyze's initial noise floor
const STATIONARY_OFFLINE_MS: usize = 500; // whole-recording flat-level duration
const STATIONARY_MS: usize = 2_500; // streaming window over which flat noise adapts the floor
const STATIONARY_SPREAD_DB: f64 = 4.0; // max − min frame spread of stationary noise
const STATIONARY_CEIL_DB: f64 = -24.0; // stationary appliance noise ceiling

/// A stretch of speech, in samples, end exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub start: usize,
    pub end: usize,
}

/// What [`analyze`] found in a clip.
#[derive(Debug, Clone)]
pub struct Analysis {
    pub segments: Vec<Segment>,
    pub speech: bool,
    pub floor_db: f64,
    pub peak_db: f64,
    pub samples: usize,
}

fn frame_len(rate: u32) -> usize {
    ((rate as usize) * FRAME_MS / 1000).max(1)
}

fn frames(ms: usize) -> usize {
    ((ms + FRAME_MS / 2) / FRAME_MS).max(1)
}

/// The level of a frame in dBFS: 10·log10(mean(x²)) with x in [−1, 1], at
/// least −120.
pub fn frame_level(frame: &[f32]) -> f64 {
    if frame.is_empty() {
        return MIN_DB;
    }
    let mean = frame
        .iter()
        .map(|value| {
            let v = *value as f64;
            v * v
        })
        .sum::<f64>()
        / frame.len() as f64;
    if mean <= 0.0 {
        MIN_DB
    } else {
        (10.0 * mean.log10()).max(MIN_DB)
    }
}

/// The highest absolute sample of a frame in dBFS.
pub fn frame_peak_db(frame: &[f32]) -> f64 {
    let peak = frame
        .iter()
        .fold(0.0f64, |max, value| max.max((*value as f64).abs()));
    if peak <= 0.0 {
        MIN_DB
    } else {
        (20.0 * peak.log10()).max(MIN_DB)
    }
}

/// Reusable scratch for [`analyze_with`] and [`measure_with`], so repeated
/// clips do not allocate the frame, floor and peak buffers every time.
#[derive(Default)]
pub(in crate::dsp) struct EnergyScratch {
    pub(in crate::dsp) levels: Vec<f64>,
    pub(in crate::dsp) signal: Vec<f64>,
    pub(in crate::dsp) recent: Vec<f64>,
    pub(in crate::dsp) peaks: Vec<f64>,
}

/// The streaming detector the whole-clip analysis runs over the frame
/// levels (Voxt's `vad.Detector`).
struct Detector<'a> {
    frame: usize,
    onset_n: usize,
    hang_n: usize,
    rise_alpha: f64,
    floor: f64,
    peak: f64,
    pos: usize,
    recent: &'a mut Vec<f64>,
    recent_pos: usize,
    recent_n: usize,
    speaking: bool,
    run: usize,
    run_start: usize,
    seg_start: usize,
    last_end: usize,
    hang: usize,
    segments: Vec<Segment>,
}

impl<'a> Detector<'a> {
    fn new(rate: u32, recent: &'a mut Vec<f64>) -> Self {
        let window = frames(STATIONARY_MS);
        recent.clear();
        recent.resize(window, 0.0);
        Self {
            frame: frame_len(rate),
            onset_n: frames(ONSET_MS),
            hang_n: frames(HANGOVER_MS),
            rise_alpha: 1.0 - (-(FRAME_MS as f64) / RISE_TAU_MS).exp(),
            floor: INIT_FLOOR_DB,
            peak: MIN_DB,
            pos: 0,
            recent,
            recent_pos: 0,
            recent_n: 0,
            speaking: false,
            run: 0,
            run_start: 0,
            seg_start: 0,
            last_end: 0,
            hang: 0,
            segments: Vec::new(),
        }
    }

    /// Advance the detector by one frame of level `e`.
    fn step(&mut self, e: f64) {
        let start = self.pos;
        let end = start + self.frame;
        self.pos = end;
        self.peak = self.peak.max(e);
        if !self.recent.is_empty() {
            self.recent[self.recent_pos] = e;
            self.recent_pos = (self.recent_pos + 1) % self.recent.len();
            if self.recent_n < self.recent.len() {
                self.recent_n += 1;
            }
        }
        if self.speaking {
            if let Some(window_min) = self.stationary_floor() {
                if window_min > self.floor {
                    self.floor = window_min;
                }
            }
            if e >= self.floor + OFFSET_DB && e > MIN_LEVEL_DB {
                self.last_end = end;
                self.hang = 0;
            } else {
                self.hang += 1;
                if self.hang >= self.hang_n {
                    self.segments.push(Segment {
                        start: self.seg_start,
                        end: self.last_end,
                    });
                    self.speaking = false;
                    self.run = 0;
                }
            }
            if e < self.floor && e > DIGITAL_SILENCE_DB {
                self.floor += (e - self.floor) * FALL_RATE;
            }
            return;
        }
        if e > self.floor + ONSET_DB && e > MIN_LEVEL_DB {
            if self.run == 0 {
                self.run_start = start;
            }
            self.run += 1;
            if self.run >= self.onset_n {
                self.speaking = true;
                self.seg_start = self.run_start;
                self.last_end = end;
                self.hang = 0;
            }
            // A candidate onset does not raise the floor.
            return;
        }
        self.run = 0;
        if e <= DIGITAL_SILENCE_DB {
        } else if e < self.floor {
            self.floor += (e - self.floor) * FALL_RATE;
        } else {
            self.floor += (e - self.floor) * self.rise_alpha;
        }
    }

    /// The minimum level of the recent frame window when every frame in the
    /// full window sits in a narrow stationary band below
    /// `STATIONARY_CEIL_DB` (such as steady appliance or fan noise).
    fn stationary_floor(&self) -> Option<f64> {
        if self.recent.is_empty() || self.recent_n < self.recent.len() {
            return None;
        }
        let mut lo = self.recent[0];
        let mut hi = self.recent[0];
        for value in &self.recent[1..] {
            lo = lo.min(*value);
            hi = hi.max(*value);
        }
        if lo <= DIGITAL_SILENCE_DB || hi > STATIONARY_CEIL_DB || hi - lo > STATIONARY_SPREAD_DB {
            return None;
        }
        Some(lo)
    }
}

/// Run the detector over a whole clip (mono at `rate` Hz). The noise floor
/// starts at a low percentile of the frame levels rather than at
/// `INIT_FLOOR_DB`, so speech at the very start is found too. A segment
/// still open at the end ends with the clip.
pub fn analyze(samples: &[f32], rate: u32) -> Analysis {
    let mut scratch = EnergyScratch::default();
    analyze_with(samples, rate, &mut scratch)
}

pub(in crate::dsp) fn analyze_with(
    samples: &[f32],
    rate: u32,
    scratch: &mut EnergyScratch,
) -> Analysis {
    let rate = rate.max(1);
    let EnergyScratch {
        levels,
        signal,
        recent,
        peaks: _,
    } = scratch;
    let frame = frame_len(rate);
    levels.clear();
    levels.extend(samples.chunks_exact(frame).map(frame_level));
    let min_flat = frames(STATIONARY_OFFLINE_MS);
    let mut detector = Detector::new(rate, recent);
    detector.floor = initial_floor(levels, INIT_FLOOR_DB, min_flat, signal);
    for level in levels.iter() {
        detector.step(*level);
    }
    let mut segments = detector.segments;
    if detector.speaking {
        segments.push(Segment {
            start: detector.seg_start,
            end: samples.len(),
        });
    }
    Analysis {
        speech: !segments.is_empty(),
        segments,
        floor_db: detector.floor,
        peak_db: detector.peak,
        samples: samples.len(),
    }
}

/// The floor percentile level of the frames that carry a signal, never
/// above `init` (all digital silence: `init`). When the entire clip stays
/// flat for at least `min_flat` frames, keep its noise level: a recording of
/// stationary noise (an air conditioner, white noise) has no pauses for the
/// floor to track.
fn initial_floor(levels: &[f64], init: f64, min_flat: usize, signal: &mut Vec<f64>) -> f64 {
    signal.clear();
    signal.extend(
        levels
            .iter()
            .copied()
            .filter(|level| *level > DIGITAL_SILENCE_DB),
    );
    if signal.is_empty() {
        return init;
    }
    signal.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let at = |share: f64| signal[((signal.len() - 1) as f64 * share) as usize];
    let p10 = at(FLOOR_PERCENTILE);
    let p90 = at(0.90);
    if signal.len() >= min_flat && p90 - p10 <= STATIONARY_SPREAD_DB && p90 <= STATIONARY_CEIL_DB {
        return p10;
    }
    p10.min(init)
}

/// The speech's level in a clip `analysis` found speech in: the power mean
/// of the frames inside its segments that count (at or over the offset
/// threshold above the floor, and above `MIN_LEVEL_DB`), and the 99th
/// percentile of their peaks; −120 for both when none counts. A lone click
/// does not hold the gain down.
pub fn measure(samples: &[f32], rate: u32, analysis: &Analysis) -> (f64, f64) {
    let mut peaks = Vec::new();
    measure_with(samples, rate, analysis, &mut peaks)
}

pub(in crate::dsp) fn measure_with(
    samples: &[f32],
    rate: u32,
    analysis: &Analysis,
    peaks: &mut Vec<f64>,
) -> (f64, f64) {
    let frame = frame_len(rate);
    let n = samples.len();
    let mut sum = 0.0f64;
    peaks.clear();
    for segment in &analysis.segments {
        let mut at = segment.start;
        let end = segment.end.min(n);
        while at + frame <= end {
            let f = &samples[at..at + frame];
            let level = frame_level(f);
            if level >= analysis.floor_db + OFFSET_DB && level > MIN_LEVEL_DB {
                sum += 10f64.powf(level / 10.0);
                peaks.push(frame_peak_db(f));
            }
            at += frame;
        }
    }
    if peaks.is_empty() {
        return (MIN_DB, MIN_DB);
    }
    peaks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let peak = peaks[(((peaks.len() - 1) as f64) * 0.99) as usize];
    let speech = (10.0 * (sum / peaks.len() as f64).log10()).max(MIN_DB);
    (speech, peak)
}
