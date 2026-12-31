//! End-to-end dictation checks with the real models: SenseVoice, X-ASR and
//! silero VAD from the app's data directory. They are ignored by default
//! because they need the installed models and the test recordings; run them
//! with the data directory in `LV_TEST_HOME`:
//!
//! ```text
//! PowerShell: $env:LV_TEST_HOME="$env:APPDATA\local-voice"
//!             cargo test --lib mic::flow_tests -- --ignored --nocapture
//! ```
//!
//! Without `LV_TEST_HOME` every test here prints a skip note and passes.
//! `sample.wav` in the data directory holds three sentences:
//! “今天天气不错。”“我们下午3点开会。”“记得带上笔记本、电脑。”

use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::audio::TARGET_RATE;

use super::engine::{load_engine, load_streaming, LoadedParts};
use super::preview::{PreviewBus, PreviewMsg, PreviewTx, Wake};
use super::recognize::{recognition_worker, RecogContext, RecogMsg, RecogTx};
use super::{Event, SessionConfig, SharedEmit};

/// The app's data directory (models + test recordings), or `None` when the
/// test is run without `LV_TEST_HOME`.
fn test_home() -> Option<PathBuf> {
    match std::env::var_os("LV_TEST_HOME") {
        Some(value) if !value.is_empty() => Some(PathBuf::from(value)),
        _ => {
            eprintln!(
                "skipped: set LV_TEST_HOME to the local-voice data directory (models + sample.wav)"
            );
            None
        }
    }
}

struct Harness {
    seg_tx: Option<RecogTx>,
    partial_tx: PreviewTx,
    rx: Receiver<Event>,
    handle: Option<JoinHandle<()>>,
}

impl Harness {
    fn send(&self, message: RecogMsg) {
        self.seg_tx
            .as_ref()
            .expect("worker is open")
            .send(message)
            .expect("send to the recognition worker");
    }

    /// Drop the request channel and wait for the worker to leave its loop.
    /// Every event the worker emitted is in `rx` afterwards.
    fn close(&mut self) {
        self.seg_tx.take();
        self.partial_tx.close();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    fn drain(&self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            events.push(event);
        }
        events
    }
}

fn finals(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Final(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn errors(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Error(message) => Some(message.clone()),
            _ => None,
        })
        .collect()
}

/// Start the recognition worker with X-ASR (drafts) and SenseVoice (finals)
/// loaded, and return the 16 kHz samples of `sample.wav`.
fn start(long_dictation: bool) -> Option<(Harness, Vec<f32>)> {
    let home = test_home()?;
    let clip =
        crate::audio::read_wav(&home.join("sample.wav")).expect("sample.wav in LV_TEST_HOME");
    let samples = crate::audio::to_target_rate(clip);
    let mut config = SessionConfig::new(home.clone());
    config.models_dir = home.join("models");
    config.threads = 4;
    config.language = Some("zh".to_string());
    config.clean_sound = true;
    let (tx, rx) = std::sync::mpsc::channel::<Event>();
    let emit: SharedEmit = Arc::new(Mutex::new(Box::new(move |event: Event| {
        let _ = tx.send(event);
    })));
    let streaming = load_streaming(&config, &emit).expect("X-ASR streaming model");
    let LoadedParts { parts, .. } = load_engine(&config, false, true).expect("SenseVoice model");
    let dictionary = Arc::new(RwLock::new(Default::default()));
    let context_terms = Arc::new(RwLock::new(Vec::new()));
    let polish = Arc::new(RwLock::new(Default::default()));
    let result_gen = Arc::new(AtomicU64::new(1));
    let (raw_seg_tx, seg_rx) = std::sync::mpsc::channel();
    let wake = Wake::new();
    let seg_tx = RecogTx::new(raw_seg_tx, Arc::clone(&wake));
    let (partial_tx, partial_rx) = PreviewBus::pair_with_wake(wake);
    let handle = std::thread::Builder::new()
        .name("local-voice-flow-test".to_string())
        .spawn(move || {
            recognition_worker(
                RecogContext {
                    parts,
                    streaming: Some(streaming),
                    dictionary,
                    context_terms,
                    voiceprint: None,
                    emit,
                    result_gen,
                    live_preview: true,
                    long_dictation,
                    pause_precompute: false,
                },
                polish,
                seg_rx,
                partial_rx,
            )
        })
        .expect("spawn recognition worker");
    Some((
        Harness {
            seg_tx: Some(seg_tx),
            partial_tx,
            rx,
            handle: Some(handle),
        },
        samples,
    ))
}

fn finish(harness: &Harness) {
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    harness.send(RecogMsg::Finish {
        fallback: None,
        gate_threshold: 0.5,
        done: done_tx,
    });
    done_rx
        .recv_timeout(Duration::from_secs(30))
        .expect("finish acknowledgement");
}

#[test]
#[ignore = "needs models: set LV_TEST_HOME"]
fn streaming_segment_final_comes_from_sensevoice() {
    let Some((mut harness, samples)) = start(false) else {
        return;
    };
    harness.send(RecogMsg::Begin { gen: 1 });
    // Draft audio for the streaming model; it is a preview, never the final.
    harness
        .partial_tx
        .send(PreviewMsg::Audio(vec![0.001f32; 4_800]));
    // First sentence of sample.wav: 0.166 s .. 1.606 s at 16 kHz.
    harness.send(RecogMsg::Segment {
        samples: samples[2_656..25_696].to_vec(),
        threshold: 0.4,
    });
    harness.partial_tx.send(PreviewMsg::Reset);
    finish(&harness);
    harness.close();
    let events = harness.drain();
    assert_eq!(errors(&events), Vec::<String>::new());
    assert_eq!(finals(&events), vec!["今天天气不错。".to_string()]);
}

#[test]
#[ignore = "needs models: set LV_TEST_HOME"]
fn streaming_fallback_audio_is_recognized_by_sensevoice() {
    let Some((mut harness, samples)) = start(false) else {
        return;
    };
    harness.send(RecogMsg::Begin { gen: 1 });
    // No VAD segment was forwarded (VAD off, or a short utterance): the whole
    // session audio is the fallback clip.
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    harness.send(RecogMsg::Finish {
        fallback: Some(samples),
        gate_threshold: 0.5,
        done: done_tx,
    });
    done_rx
        .recv_timeout(Duration::from_secs(30))
        .expect("finish acknowledgement");
    harness.close();
    let events = harness.drain();
    assert_eq!(errors(&events), Vec::<String>::new());
    let finals = finals(&events);
    assert_eq!(finals.len(), 1, "{finals:?}");
    assert!(finals[0].contains("今天天气不错"), "{:?}", finals[0]);
    assert!(finals[0].contains("我们下午3点开会"), "{:?}", finals[0]);
}

#[test]
#[ignore = "needs models: set LV_TEST_HOME"]
fn long_dictation_collects_segments_into_one_final() {
    let Some((mut harness, samples)) = start(true) else {
        return;
    };
    harness.send(RecogMsg::Begin { gen: 1 });
    harness.send(RecogMsg::Segment {
        samples: samples[2_656..25_696].to_vec(),
        threshold: 0.4,
    });
    harness.partial_tx.send(PreviewMsg::Reset);
    harness.send(RecogMsg::Segment {
        samples: samples[31_840..59_488].to_vec(),
        threshold: 0.4,
    });
    harness.partial_tx.send(PreviewMsg::Reset);
    std::thread::sleep(Duration::from_millis(300));
    let early = finals(&harness.drain());
    assert!(early.is_empty(), "long dictation emitted early: {early:?}");
    finish(&harness);
    harness.close();
    let events = harness.drain();
    assert_eq!(errors(&events), Vec::<String>::new());
    let finals = finals(&events);
    assert_eq!(finals.len(), 1, "{finals:?}");
    assert!(finals[0].contains("今天天气不错"), "{:?}", finals[0]);
    assert!(finals[0].contains("我们下午3点开会"), "{:?}", finals[0]);
}

/// The test recording itself: 16 kHz mono, long enough for the three
/// sentences the other tests address by sample range.
#[test]
#[ignore = "needs models: set LV_TEST_HOME"]
fn sample_recording_is_present() {
    let Some(home) = test_home() else {
        return;
    };
    let clip = crate::audio::read_wav(&home.join("sample.wav")).expect("sample.wav");
    let samples = crate::audio::to_target_rate(clip);
    assert_eq!(TARGET_RATE, 16_000);
    assert!(
        samples.len() > TARGET_RATE as usize * 6,
        "sample.wav is too short: {} samples",
        samples.len()
    );
}
