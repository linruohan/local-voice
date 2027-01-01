pub use session::Session;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use anyhow::{bail, Result};

use crate::dictionary::Dictionary;
use crate::gate::Voiceprint;
use crate::rewrite::PolishOptions;

mod chunk;
mod decode;
mod engine;
mod handle;
mod listen;
mod preview;
mod recognize;
mod session;
mod stream;
mod tail;
mod voicegate;

pub use listen::silence_stop_limit;

mod config;
mod consts;
mod polish;
pub use config::SessionConfig;
pub(in crate::mic) use consts::*;
pub(in crate::mic) use polish::{finish_text, polish_text};

pub type SharedDictionary = Arc<RwLock<Dictionary>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Ready,
    Status(String),
    Partial(String),
    Final(String),
    Error(String),
    Stopped,
    /// sherpa-onnx runtime version, reported once after the engine loads so
    /// the UI never needs to load the DLL just to show it.
    Version(String),
}

#[derive(Debug)]
pub enum Command {
    Start,
    Warmup,
    Stop(u64),
    Cancel(u64),
    Unload,
    Enroll {
        clips: Vec<Vec<f32>>,
        reply: Sender<std::result::Result<Voiceprint, String>>,
    },
    Exit,
}

/// Events are emitted from the worker and the recognition thread; the shared
/// boxed closure keeps the `Session::start` signature simple.
pub(super) type SharedEmit = Arc<Mutex<Box<dyn Fn(Event) + Send>>>;

pub(super) fn emit_event(emit: &SharedEmit, event: Event) {
    if let Ok(guard) = emit.lock() {
        guard(event);
    }
}

pub(super) fn read_dictionary(
    dictionary: &SharedDictionary,
) -> std::sync::RwLockReadGuard<'_, Dictionary> {
    dictionary
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(super) type SharedContext = Arc<RwLock<Vec<String>>>;

/// Polish options shared with the recognition thread. A generation counter
/// lets the hot loop skip the full (vector-comparing) options check unless
/// the settings were actually replaced.
pub(super) struct PolishState {
    options: RwLock<PolishOptions>,
    generation: AtomicU64,
}

impl PolishState {
    pub(super) fn new(options: PolishOptions) -> Self {
        Self {
            options: RwLock::new(options),
            generation: AtomicU64::new(0),
        }
    }

    pub(super) fn set(&self, options: PolishOptions) {
        let mut guard = self
            .options
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = options;
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub(super) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(super) fn snapshot(&self) -> PolishOptions {
        self.options
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

pub(super) type SharedPolish = Arc<PolishState>;

pub(super) fn shared_polish(options: PolishOptions) -> SharedPolish {
    Arc::new(PolishState::new(options))
}

pub(super) fn read_polish(polish: &SharedPolish) -> PolishOptions {
    polish.snapshot()
}

pub(super) fn refresh_polish(
    polish: &SharedPolish,
    current: &mut PolishOptions,
    seen_generation: &mut u64,
) {
    let generation = polish.generation();
    if generation != *seen_generation {
        *current = polish.snapshot();
        *seen_generation = generation;
    }
}

static LAST_FINAL_REPAIRED: AtomicBool = AtomicBool::new(false);

/// True when the latest finished sentence was rewritten by speech repair.
pub fn take_last_final_repaired() -> bool {
    LAST_FINAL_REPAIRED.swap(false, Ordering::Relaxed)
}

pub(super) fn wait_recog_done(
    done_rx: Receiver<()>,
    timeout: Duration,
    what: &str,
    result_gen: &AtomicU64,
) -> Result<()> {
    match done_rx.recv_timeout(timeout) {
        Ok(()) => Ok(()),
        Err(_) => {
            invalidate_results(result_gen);
            bail!("{what}超时")
        }
    }
}

pub(super) fn invalidate_results(result_gen: &AtomicU64) {
    result_gen.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn results_are_live(started_gen: u64, result_gen: &AtomicU64) -> bool {
    started_gen != 0 && started_gen == result_gen.load(Ordering::Relaxed)
}

mod worker;

#[cfg(test)]
use engine::Preroll;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod handle_tests;

#[cfg(test)]
mod flow_tests;
