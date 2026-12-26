//! Tuned parameters for the sound stage. Levels are dBFS, gains dB.

/// The rate used when a caller passes 0.
pub const DEFAULT_RATE: u32 = 16_000;

/// The level of a silent frame (and of "no speech at all").
pub const MIN_DB: f64 = -120.0;

/// A gain smaller than this is not worth applying: the speech is left as it is.
pub const MIN_GAIN_DB: f64 = 0.5;

#[derive(Debug, Clone, Copy)]
pub struct Params {
    /// The high-pass corner: 80 Hz.
    pub high_pass_hz: f64,
    /// The speech level (the RMS of its frames) a quiet voice is raised to,
    /// by at most `max_gain_db`: −23 dBFS and +12 dB. Speech louder than
    /// `loud_db` is lowered to it, by at most `max_cut_db`: −12 dBFS and 6 dB.
    /// Speech in between is left as it is.
    pub target_db: f64,
    pub max_gain_db: f64,
    pub loud_db: f64,
    pub max_cut_db: f64,
    /// The highest a gain may lift the noise floor: −50 dBFS.
    pub noise_ceil_db: f64,
    /// The limiter's ceiling: no sample goes out louder (−1 dBFS).
    pub ceiling_db: f64,
    /// How much the limiter may take off the speech's peaks (their 99th
    /// percentile): a gain that would need more is smaller (6 dB).
    pub limit_db: f64,
    /// The limiter's release: 50 ms.
    pub release_ms: f64,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            high_pass_hz: 80.0,
            target_db: -23.0,
            max_gain_db: 12.0,
            loud_db: -12.0,
            max_cut_db: 6.0,
            noise_ceil_db: -50.0,
            ceiling_db: -1.0,
            limit_db: 6.0,
            release_ms: 50.0,
        }
    }
}

impl Params {
    pub fn rate(rate: u32) -> u32 {
        if rate == 0 {
            DEFAULT_RATE
        } else {
            rate
        }
    }

    /// The gain for speech at `speech_db` over a noise floor at `floor_db`,
    /// with its peaks at `peak_db`: up to `target_db` when quieter, by at
    /// most `max_gain_db`, without lifting the floor over `noise_ceil_db` or
    /// asking the limiter for more than `limit_db`; down to `loud_db` when
    /// louder, by at most `max_cut_db`; else 0. No speech (`speech_db` at or
    /// under −120 dBFS): 0.
    pub fn gain_for(&self, speech_db: f64, floor_db: f64, peak_db: f64) -> f64 {
        let gain = if speech_db <= MIN_DB || speech_db.is_nan() {
            return 0.0;
        } else if speech_db < self.target_db {
            (self.target_db - speech_db)
                .min(self.max_gain_db)
                .min(self.noise_ceil_db - floor_db)
                .min(self.ceiling_db + self.limit_db - peak_db)
                .max(0.0)
        } else if speech_db > self.loud_db {
            (self.loud_db - speech_db).max(-self.max_cut_db)
        } else {
            0.0
        };
        if gain.abs() < MIN_GAIN_DB {
            0.0
        } else {
            gain
        }
    }
}

pub fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}
