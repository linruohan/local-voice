//! Recognition-flow checks that need no models: the worker's state is driven
//! directly through `handle_message`, so the paths that do not reach the
//! SenseVoice recognizer (long dictation, Finish, Discard, preview discard,
//! error reporting) are locked in without the ~230 MB model.

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::audio::TARGET_RATE;
use crate::dictionary::Dictionary;
use crate::pipeline::RecognitionParts;
use crate::rewrite::PolishOptions;

use super::handle::{discard_preview_until_reset, handle_message};
use super::preview::{PreviewBus, PreviewMsg, PreviewRx};
use super::recognize::RecogMsg;
use super::stream::StreamDecode;
use super::{Event, SharedContext, SharedDictionary, SharedEmit};

/// A recognition worker's state without any models: every path that does
/// not reach the SenseVoice recognizer can be driven directly.
struct Flow {
    parts: RecognitionParts,
    dictionary: SharedDictionary,
    context_terms: SharedContext,
    polish: PolishOptions,
    emit: SharedEmit,
    events: Arc<Mutex<Vec<Event>>>,
    partial_shown: bool,
    partial_rx: PreviewRx,
    stream: Option<crate::abi::OnlineStream>,
    decode: StreamDecode,
    result_gen: AtomicU64,
}

impl Flow {
    fn new(long_dictation: bool) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let emit: SharedEmit = Arc::new(Mutex::new(Box::new(move |event: Event| {
            sink.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(event);
        })));
        let (partial_tx, partial_rx) = PreviewBus::pair();
        drop(partial_tx);
        let mut decode = StreamDecode::new(long_dictation, false);
        decode.gen = 1;
        Self {
            parts: RecognitionParts {
                recognizer: None,
                extractor: None,
                clean: true,
            },
            dictionary: Arc::new(RwLock::new(Dictionary::default())),
            context_terms: Arc::new(RwLock::new(Vec::new())),
            polish: PolishOptions::default(),
            emit,
            events,
            partial_shown: false,
            partial_rx,
            stream: None,
            decode,
            result_gen: AtomicU64::new(1),
        }
    }

    fn send(&mut self, message: RecogMsg) -> bool {
        let Self {
            parts,
            dictionary,
            context_terms,
            polish,
            emit,
            partial_shown,
            partial_rx,
            stream,
            decode,
            result_gen,
            ..
        } = self;
        handle_message(
            message,
            parts,
            dictionary,
            context_terms,
            polish,
            None,
            emit,
            partial_shown,
            partial_rx,
            stream,
            None,
            decode,
            result_gen,
        )
    }

    fn events(&self) -> Vec<Event> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn finals(&self) -> Vec<String> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Final(text) => Some(text),
                _ => None,
            })
            .collect()
    }

    fn errors(&self) -> Vec<String> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Error(message) => Some(message),
                _ => None,
            })
            .collect()
    }
}

fn finish_message() -> (RecogMsg, std::sync::mpsc::Receiver<()>) {
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    (
        RecogMsg::Finish {
            fallback: None,
            gate_threshold: 0.5,
            done: done_tx,
        },
        done_rx,
    )
}

#[test]
fn long_dictation_keeps_text_across_resets_and_releases_one_final() {
    let mut flow = Flow::new(true);
    flow.decode.committed_final = "今天天气不错。".to_string();
    // Between two segments the streaming draft state resets; the long
    // dictation text collected so far has to survive it.
    flow.decode.reset_utterance();
    assert!(flow.decode.long.enabled);
    assert_eq!(flow.decode.committed_final, "今天天气不错。");
    crate::long::append_segment(&mut flow.decode.committed_final, "我们下午3点开会。");

    let (message, done_rx) = finish_message();
    assert!(flow.send(message));
    assert!(done_rx.try_recv().is_ok());
    assert_eq!(
        flow.finals(),
        vec!["今天天气不错。我们下午3点开会。".to_string()]
    );
    assert!(flow.decode.committed_final.is_empty());
    assert!(flow.decode.long.enabled, "long dictation stays on");
}

#[test]
fn finish_without_fallback_outside_long_dictation_emits_nothing() {
    let mut flow = Flow::new(false);
    let (message, done_rx) = finish_message();
    assert!(flow.send(message));
    assert!(done_rx.try_recv().is_ok());
    assert!(flow.finals().is_empty(), "{:?}", flow.events());
}

#[test]
fn begin_and_discard_drop_the_long_dictation_text() {
    let mut flow = Flow::new(true);
    flow.decode.committed_final = "旧话".to_string();
    assert!(flow.send(RecogMsg::Begin { gen: 1 }));
    assert!(flow.decode.committed_final.is_empty());

    flow.decode.committed_final = "旧话".to_string();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    assert!(flow.send(RecogMsg::Discard { done: done_tx }));
    assert!(done_rx.try_recv().is_ok());
    assert!(flow.decode.committed_final.is_empty());
    assert!(flow.finals().is_empty(), "{:?}", flow.events());
}

#[test]
fn short_segments_are_ignored_without_touching_the_recognizer() {
    let mut flow = Flow::new(false);
    let samples = vec![0.05f32; TARGET_RATE as usize / 8];
    assert!(flow.send(RecogMsg::Segment {
        samples,
        threshold: 0.4,
    }));
    assert!(flow.events().is_empty(), "{:?}", flow.events());
}

#[test]
fn a_segment_without_sensevoice_reports_the_error_and_stops_the_worker() {
    let mut flow = Flow::new(false);
    let samples = vec![0.05f32; TARGET_RATE as usize];
    assert!(!flow.send(RecogMsg::Segment {
        samples,
        threshold: 0.4,
    }));
    let errors = flow.errors();
    assert_eq!(errors.len(), 1, "{:?}", flow.events());
    assert!(errors[0].contains("SenseVoice"), "{errors:?}");
    assert!(flow.finals().is_empty());
}

#[test]
fn fallback_without_sensevoice_reports_the_error_but_finishes_cleanly() {
    let mut flow = Flow::new(false);
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let audio = vec![0.05f32; TARGET_RATE as usize];
    assert!(flow.send(RecogMsg::Finish {
        fallback: Some(audio),
        gate_threshold: 0.5,
        done: done_tx,
    }));
    assert!(done_rx.try_recv().is_ok());
    assert_eq!(flow.errors().len(), 1, "{:?}", flow.events());
    assert!(flow.finals().is_empty());
}

#[test]
fn preview_discard_stops_at_the_reset_boundary() {
    let (tx, rx) = PreviewBus::pair();
    tx.send(PreviewMsg::Audio(vec![1.0]));
    tx.send(PreviewMsg::Audio(vec![2.0]));
    tx.send(PreviewMsg::Reset);
    tx.send(PreviewMsg::Audio(vec![3.0]));
    discard_preview_until_reset(&rx);
    match rx.try_recv() {
        Ok(PreviewMsg::Audio(chunk)) => assert_eq!(chunk, vec![3.0]),
        Ok(_) => panic!("expected the next sentence's audio"),
        Err(_) => panic!("expected the next sentence's audio"),
    }
    tx.close();
}

#[test]
fn preview_discard_without_a_reset_yet_does_not_block() {
    let (tx, rx) = PreviewBus::pair();
    tx.send(PreviewMsg::Audio(vec![1.0]));
    tx.send(PreviewMsg::Audio(vec![2.0]));
    let started = Instant::now();
    discard_preview_until_reset(&rx);
    assert!(started.elapsed() < Duration::from_millis(100));
    assert!(rx.try_recv().is_err());
    tx.close();
}
