mod chunk;
mod decode;
mod hotwords;

pub(in crate::mic) use chunk::{send_filtered_stream_audio, RmsGate, StreamChunker};
pub(in crate::mic) use decode::StreamDecode;
pub(in crate::mic) use hotwords::{open_stream, session_hotwords};
