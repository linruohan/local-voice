use std::time::Duration;

use crate::audio::TARGET_RATE;

pub(in crate::mic) const PARTIAL_INTERVAL: Duration = Duration::from_millis(1_800);
pub(in crate::mic) const PARTIAL_MIN_SECONDS: f32 = 0.8;
pub(in crate::mic) const PARTIAL_GROW_SECONDS: f32 = 0.35;
pub(in crate::mic) const IDLE_TIMEOUT: Duration = Duration::from_millis(50);
pub(in crate::mic) const PARTIAL_WINDOW_SECONDS: f32 = 12.0;
/// Draft decoding only needs the latest stretch of speech. The 12 s buffer
/// stays for the short-utterance fallback; the preview itself stays cheap.
pub(in crate::mic) const PREVIEW_DECODE_SECONDS: f32 = 4.0;
/// Streaming drafts refresh at most this often. Audio still feeds the decoder
/// on every chunk so the final transcript stays complete.
pub(in crate::mic) const PREVIEW_TEXT_INTERVAL: Duration = Duration::from_millis(100);
/// Keep listening for trailing microphone data after the key is released so
/// fast releases do not swallow the last syllable. The tail ends as soon as
/// the audio goes quiet (with a hard cap), so releasing after speech does
/// not add a fixed delay before the final text appears.
pub(in crate::mic) const TAIL_STEP: Duration = Duration::from_millis(60);
pub(in crate::mic) const TAIL_QUIET_MS: u32 = 300;
/// After release, if speech was already quiet this long, only drain leftover
/// device frames instead of waiting out the normal tail window.
pub(in crate::mic) const TAIL_DRAIN_MS: u32 = 80;
pub(in crate::mic) const SHORT_HOLD: Duration = Duration::from_millis(1_500);
pub(in crate::mic) const SHORT_TAIL_LIMIT: Duration = Duration::from_millis(800);
pub(in crate::mic) const LONG_TAIL_LIMIT: Duration = Duration::from_millis(160);
/// Zipformer needs right-context after the last syllable. Feed decoder silence
/// instead of waiting on the wall clock. Tail audio already decoded after
/// release counts toward this budget, so a quiet tail shortens the pad.
pub(in crate::mic) const DECODER_SILENCE_SECONDS: f32 = 1.6;
pub(in crate::mic) const DECODER_SILENCE_ENDPOINT_SECONDS: f32 = 1.2;
pub(in crate::mic) const DECODER_SILENCE_CONSERVATIVE_SECONDS: f32 = 2.4;
pub(in crate::mic) const DECODER_SILENCE_STEP_SECONDS: f32 = 0.2;
pub(in crate::mic) const DECODER_SILENCE_STABLE_SECONDS: f32 = 0.6;
pub(in crate::mic) const DECODER_SILENCE_MIN_PAD_SECONDS: f32 = 0.2;
pub(in crate::mic) const DECODER_SILENCE_CREDIT_CAP_SECONDS: f32 = 0.5;
pub(in crate::mic) const TRAILING_QUIET_RMS: f32 = 0.02;
pub(in crate::mic) const PREVIEW_AUDIO_CAP: usize = 64;
/// Segment finalize waits this long for the capture thread to mark the
/// utterance boundary. The Reset is sent immediately after the segment.
pub(in crate::mic) const RESET_WAIT: Duration = Duration::from_millis(200);
pub(in crate::mic) const FINISH_WAIT: Duration = Duration::from_secs(30);
pub(in crate::mic) const DISCARD_WAIT: Duration = Duration::from_secs(5);
pub(in crate::mic) const STARTUP_SAMPLES: usize = TARGET_RATE as usize * 1600 / 1000;
pub(in crate::mic) const STARTUP_CHUNK: usize = TARGET_RATE as usize * 30 / 1000;
pub(in crate::mic) const STREAM_CHUNK: usize = TARGET_RATE as usize * 40 / 1000;
/// VAD segments closer than this still belong to the same speech run, so the
/// relaxed `continue_threshold` applies to their voiceprint gate.
pub(in crate::mic) const CONTINUE_GAP_SAMPLES: usize = TARGET_RATE as usize / 2;
