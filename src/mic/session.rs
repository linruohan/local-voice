use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{bail, Result};

use crate::dictionary::Dictionary;
use crate::gate::Voiceprint;
use crate::rewrite::PolishOptions;

use super::worker::{worker, WorkerArgs};
use super::{
    Command, Event, SessionConfig, SharedContext, SharedDictionary, SharedEmit, SharedPolish,
};

pub struct Session {
    commands: Sender<Command>,
    recording: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    press_id: Arc<AtomicU64>,
    result_gen: Arc<AtomicU64>,
    dictionary: SharedDictionary,
    context_terms: SharedContext,
    polish: SharedPolish,
    handle: Option<JoinHandle<()>>,
}

impl Session {
    pub fn start<F>(config: SessionConfig, auto_start: bool, emit: F) -> Session
    where
        F: Fn(Event) + Send + 'static,
    {
        let (commands, receiver) = mpsc::channel::<Command>();
        let recording = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&recording);
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_flag = Arc::clone(&cancelled);
        let press_id = Arc::new(AtomicU64::new(0));
        let press_flag = Arc::clone(&press_id);
        let result_gen = Arc::new(AtomicU64::new(0));
        let result_flag = Arc::clone(&result_gen);
        let dictionary = Arc::clone(&config.dictionary);
        let context_terms = Arc::clone(&config.context_terms);
        let polish = Arc::new(RwLock::new(config.polish.clone()));
        let polish_thread = Arc::clone(&polish);
        let shared: SharedEmit = Arc::new(Mutex::new(Box::new(emit)));
        let shared_thread = Arc::clone(&shared);
        let handle = std::thread::spawn(move || {
            worker(WorkerArgs {
                config,
                commands: receiver,
                recording: flag,
                cancelled: cancel_flag,
                press_id: press_flag,
                result_gen: result_flag,
                polish: polish_thread,
                emit: shared_thread,
            });
        });
        let session = Self {
            commands,
            recording,
            cancelled,
            press_id,
            result_gen,
            dictionary,
            context_terms,
            polish,
            handle: Some(handle),
        };
        if auto_start {
            let _ = session.press();
        }
        session
    }

    /// Swap in an updated dictionary without reloading the models; the next
    /// partial, segment and fallback pass all use it immediately.
    pub fn set_dictionary(&self, dictionary: Dictionary) {
        let mut guard = self
            .dictionary
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = dictionary;
    }

    /// Swap polish options without reloading the models.
    pub fn set_polish(&self, polish: PolishOptions) {
        let mut guard = self
            .polish
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = polish;
    }

    pub fn set_context_terms(&self, terms: Vec<String>) {
        let mut guard = self
            .context_terms
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = terms;
    }

    /// Load models on the worker without opening a capture turn. The next
    /// press can start immediately if warmup already finished.
    pub fn warmup(&self) -> bool {
        self.commands.send(Command::Warmup).is_ok()
    }

    pub fn press(&self) -> bool {
        // Arm immediately so a late Stopped from the previous turn cannot look
        // like this new capture has already finished.
        self.press_id.fetch_add(1, Ordering::Relaxed);
        self.result_gen.fetch_add(1, Ordering::Relaxed);
        self.cancelled.store(false, Ordering::Relaxed);
        self.recording.store(true, Ordering::Relaxed);
        if self.commands.send(Command::Start).is_err() {
            self.recording.store(false, Ordering::Relaxed);
            return false;
        }
        true
    }

    pub fn release(&self) -> bool {
        let stopped_id = self.press_id.load(Ordering::Relaxed);
        self.recording.store(false, Ordering::Relaxed);
        self.commands.send(Command::Stop(stopped_id)).is_ok()
    }

    /// Stop the current utterance without emitting a final transcript.
    pub fn cancel(&self) -> bool {
        let stopped_id = self.press_id.load(Ordering::Relaxed);
        self.cancelled.store(true, Ordering::Relaxed);
        self.recording.store(false, Ordering::Relaxed);
        self.commands.send(Command::Cancel(stopped_id)).is_ok()
    }

    /// Drop the resident models while keeping the session thread alive, so the
    /// next press can reload without rebuilding the worker.
    pub fn unload(&self) -> bool {
        self.recording.store(false, Ordering::Relaxed);
        self.commands.send(Command::Unload).is_ok()
    }

    /// Build a voiceprint on the session worker so enrollment can reuse the
    /// already loaded VAD and speaker models.
    pub fn build_voiceprint(&self, clips: Vec<Vec<f32>>) -> Result<Voiceprint> {
        let (reply, answer) = mpsc::channel();
        self.commands
            .send(Command::Enroll { clips, reply })
            .map_err(|_| anyhow::anyhow!("识别会话已退出"))?;
        match answer.recv_timeout(Duration::from_secs(60)) {
            Ok(Ok(print)) => Ok(print),
            Ok(Err(error)) => bail!("{error}"),
            Err(_) => bail!("生成声纹超时"),
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recording.load(Ordering::Relaxed)
    }

    pub fn is_finished(&self) -> bool {
        self.handle
            .as_ref()
            .map(|handle| handle.is_finished())
            .unwrap_or(true)
    }

    pub fn shutdown(&mut self) {
        self.stop_worker();
    }

    fn stop_worker(&mut self) {
        // capture() waits on this flag. Clearing it first lets the worker
        // leave the microphone loop and observe Exit, so join cannot hang
        // if the session is dropped while the key is still held.
        self.recording.store(false, Ordering::Relaxed);
        let _ = self.commands.send(Command::Exit);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop_worker();
    }
}
