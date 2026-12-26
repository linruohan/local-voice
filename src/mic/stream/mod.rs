mod chunk;
mod decode;
mod hotwords;

pub(in crate::mic) use chunk::{send_stream_audio, RmsGate, StreamChunker};
#[cfg(test)]
pub(in crate::mic) use decode::{
    decoder_silence_budget, remaining_silence_budget, silence_pad_ready, silence_should_stop,
    take_audio_until_reset,
};
pub(in crate::mic) use decode::{finalize_stream_text, StreamDecode};
pub(in crate::mic) use hotwords::open_stream;
