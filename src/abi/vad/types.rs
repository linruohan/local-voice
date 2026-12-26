/// Tuning for the silero voice activity detector, grouped so call sites stay
/// readable; see `pipeline::VAD_PARAMS` for the values the app uses.
#[derive(Debug, Clone, Copy)]
pub struct VadParams {
    pub threshold: f32,
    pub min_silence: f32,
    pub min_speech: f32,
    pub max_speech: f32,
    pub window_size: i32,
    pub buffer_seconds: f32,
}

pub struct Segment {
    pub start: i32,
    pub samples: Vec<f32>,
}
