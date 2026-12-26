use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, TryRecvError};
use std::time::Duration;

use super::preview::{PreviewBus, PreviewMsg};
use super::stream::{
    decoder_silence_budget, remaining_silence_budget, silence_pad_ready, silence_should_stop,
    take_audio_until_reset, RmsGate, StreamChunker,
};
use super::voicegate::{gate_from_embedding, preview_raw_changed, GateDecision};
use super::{
    results_are_live, silence_stop_limit, trim_preroll, wait_recog_done, PREVIEW_AUDIO_CAP,
    STARTUP_CHUNK, STARTUP_SAMPLES, STREAM_CHUNK,
};

#[test]
fn rms_gate_needs_two_of_the_last_three_windows() {
    let mut gate = RmsGate::default();
    let quiet = vec![0.0f32; RmsGate::CHUNK];
    let loud = vec![0.2f32; RmsGate::CHUNK];
    gate.observe(&quiet);
    assert!(!gate.allows_preview());
    gate.observe(&loud);
    assert!(!gate.allows_preview());
    gate.observe(&loud);
    assert!(gate.allows_preview());
    gate.observe(&quiet);
    gate.observe(&quiet);
    assert!(!gate.allows_preview());
}

#[test]
fn preroll_keeps_only_the_latest_window() {
    let mut preroll: Vec<f32> = (0..20).map(|value| value as f32).collect();
    trim_preroll(&mut preroll, 1_000, 10);
    assert_eq!(
        preroll,
        (10..20).map(|value| value as f32).collect::<Vec<_>>()
    );
}

#[test]
fn startup_chunks_begin_with_thirty_milliseconds() {
    let mut chunker = StreamChunker::new();
    let first = chunker.push(&vec![0.1; STARTUP_CHUNK]);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].len(), STARTUP_CHUNK);
    let second = chunker.push(&vec![0.1; STREAM_CHUNK]);
    assert_eq!(second[0].len(), STREAM_CHUNK);
    let mut fed = STARTUP_CHUNK + STREAM_CHUNK;
    while fed + STREAM_CHUNK < STARTUP_SAMPLES {
        let blocks = chunker.push(&vec![0.1; STREAM_CHUNK]);
        assert_eq!(blocks[0].len(), STREAM_CHUNK);
        fed += STREAM_CHUNK;
    }
    let align = STARTUP_SAMPLES - fed;
    let blocks = chunker.push(&vec![0.1; align]);
    assert_eq!(blocks[0].len(), align);
    let later = chunker.push(&vec![0.1; STREAM_CHUNK]);
    assert_eq!(later[0].len(), STREAM_CHUNK);
}

#[test]
fn silence_stop_waits_three_seconds_before_speech() {
    assert_eq!(silence_stop_limit(800, false), 3_000);
    assert_eq!(silence_stop_limit(4_000, false), 4_000);
    assert_eq!(silence_stop_limit(800, true), 800);
}

#[test]
fn decoder_silence_stops_early_once_text_is_stable() {
    assert!(!silence_should_stop(0.4, 0.4, true, false, 0.0));
    assert!(silence_should_stop(0.8, 0.6, true, false, 0.0));
    assert!(!silence_should_stop(0.8, 0.6, false, false, 0.0));
    assert!(silence_should_stop(1.2, 0.6, false, false, 0.0));
    assert!(!silence_should_stop(1.6, 0.6, false, true, 0.0));
    assert!(silence_should_stop(1.6, 0.6, true, true, 0.0));
    assert!(silence_should_stop(0.8, 0.6, false, false, 0.4));
    assert_eq!(decoder_silence_budget(false, true), 1.2);
    assert_eq!(decoder_silence_budget(false, false), 1.6);
    assert_eq!(decoder_silence_budget(true, false), 2.4);
    assert_eq!(remaining_silence_budget(1.6, 0.5), 1.1);
    assert_eq!(remaining_silence_budget(0.8, 0.5), 0.3);
    assert!(silence_pad_ready(0.2, true, false, "开会"));
    assert!(!silence_pad_ready(0.1, true, false, "开会"));
    assert!(!silence_pad_ready(0.4, false, false, "开会"));
    assert!(!silence_pad_ready(0.4, true, true, "开会"));
    assert!(!silence_pad_ready(0.4, true, false, "  "));
}

#[test]
fn quiet_release_only_drains_leftover_frames() {
    use super::tail::tail_capture_limit;
    use super::{LONG_TAIL_LIMIT, SHORT_TAIL_LIMIT, TAIL_DRAIN_MS};
    use std::time::Duration;

    assert_eq!(
        tail_capture_limit(false, SHORT_TAIL_LIMIT, 300, false),
        Duration::from_millis(u64::from(TAIL_DRAIN_MS))
    );
    assert_eq!(
        tail_capture_limit(false, SHORT_TAIL_LIMIT, 120, false),
        LONG_TAIL_LIMIT
    );
    assert_eq!(
        tail_capture_limit(true, SHORT_TAIL_LIMIT, 0, false),
        SHORT_TAIL_LIMIT
    );
    assert_eq!(
        tail_capture_limit(true, SHORT_TAIL_LIMIT, 400, true),
        LONG_TAIL_LIMIT
    );
}

#[test]
fn preview_bus_drops_the_oldest_audio_when_full() {
    let (tx, rx) = PreviewBus::pair();
    for index in 0..(PREVIEW_AUDIO_CAP + 3) {
        tx.send(PreviewMsg::Audio(vec![index as f32]));
    }
    tx.send(PreviewMsg::Reset);
    let mut audio = Vec::new();
    let mut saw_reset = false;
    while let Ok(message) = rx.try_recv() {
        match message {
            PreviewMsg::Audio(chunk) => audio.push(chunk[0] as usize),
            PreviewMsg::Reset => saw_reset = true,
            PreviewMsg::Snapshot(_) => {}
        }
    }
    assert_eq!(audio.len(), PREVIEW_AUDIO_CAP);
    assert_eq!(audio[0], 3);
    assert!(saw_reset);
    assert_eq!(rx.take_dropped(), 3);
    tx.close();
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Disconnected)));
}

#[test]
fn finalize_drain_stops_at_the_reset_boundary() {
    let (tx, rx) = PreviewBus::pair();
    tx.send(PreviewMsg::Audio(vec![1.0]));
    tx.send(PreviewMsg::Audio(vec![2.0]));
    tx.send(PreviewMsg::Reset);
    tx.send(PreviewMsg::Audio(vec![3.0]));
    let chunks = take_audio_until_reset(&rx);
    assert_eq!(chunks, vec![vec![1.0], vec![2.0]]);
    match rx.try_recv() {
        Ok(PreviewMsg::Audio(chunk)) => assert_eq!(chunk, vec![3.0]),
        Ok(_) => panic!("expected audio after reset"),
        Err(_) => panic!("expected audio after reset"),
    }
    rx.push_front(PreviewMsg::Reset);
    assert!(rx.take_reset());
    assert!(!rx.take_reset());
}

#[test]
fn finalize_drain_waits_for_a_late_reset() {
    let (tx, rx) = PreviewBus::pair();
    tx.send(PreviewMsg::Audio(vec![1.0]));
    let sender = tx.clone();
    let waiter = std::thread::spawn(move || take_audio_until_reset(&rx));
    std::thread::sleep(Duration::from_millis(20));
    sender.send(PreviewMsg::Audio(vec![2.0]));
    sender.send(PreviewMsg::Reset);
    sender.send(PreviewMsg::Audio(vec![3.0]));
    let chunks = waiter.join().expect("drain thread");
    assert_eq!(chunks, vec![vec![1.0], vec![2.0]]);
}

#[test]
fn finish_timeout_invalidates_late_results() {
    let (_tx, rx) = mpsc::channel();
    let gen = AtomicU64::new(3);
    let error =
        wait_recog_done(rx, Duration::from_millis(20), "定稿识别", &gen).expect_err("timeout");
    assert!(error.to_string().contains("超时"));
    assert_eq!(gen.load(Ordering::Relaxed), 4);
    assert!(!results_are_live(3, &gen));
}

#[test]
fn embed_failure_allows_the_clip() {
    assert_eq!(
        gate_from_embedding(None, 0.5),
        GateDecision::AllowEmbedFailed
    );
    assert_eq!(gate_from_embedding(Some(0.8), 0.5), GateDecision::Allow);
    assert_eq!(gate_from_embedding(Some(0.2), 0.5), GateDecision::Reject);
}

#[test]
fn unchanged_preview_raw_skips_refresh() {
    assert!(!preview_raw_changed("你好", "你好"));
    assert!(preview_raw_changed("你好啊", "你好"));
}
