use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::PREVIEW_AUDIO_CAP;

pub(super) enum PreviewMsg {
    Snapshot(Vec<f32>),
    Audio(Vec<f32>),
    Reset,
}

pub(super) struct PreviewBus {
    pub(super) queue: Mutex<VecDeque<PreviewMsg>>,
    ready: Condvar,
    pub(super) closed: AtomicBool,
    pub(super) dropped: AtomicUsize,
    audio_queued: AtomicUsize,
    pool: Mutex<Vec<Vec<f32>>>,
}

#[derive(Clone)]
pub(super) struct PreviewTx {
    pub(super) bus: Arc<PreviewBus>,
}

pub(super) struct PreviewRx {
    pub(super) bus: Arc<PreviewBus>,
}

impl PreviewBus {
    pub(super) fn pair() -> (PreviewTx, PreviewRx) {
        let bus = Arc::new(Self {
            queue: Mutex::new(VecDeque::new()),
            ready: Condvar::new(),
            closed: AtomicBool::new(false),
            dropped: AtomicUsize::new(0),
            audio_queued: AtomicUsize::new(0),
            pool: Mutex::new(Vec::new()),
        });
        (
            PreviewTx {
                bus: Arc::clone(&bus),
            },
            PreviewRx { bus },
        )
    }

    pub(super) fn send(&self, msg: PreviewMsg) {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if matches!(msg, PreviewMsg::Audio(_))
            && self.audio_queued.load(Ordering::Relaxed) >= PREVIEW_AUDIO_CAP
        {
            if let Some(index) = queue
                .iter()
                .position(|item| matches!(item, PreviewMsg::Audio(_)))
            {
                if let Some(PreviewMsg::Audio(chunk)) = queue.remove(index) {
                    self.recycle(chunk);
                    self.audio_queued.fetch_sub(1, Ordering::Relaxed);
                }
                self.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
        if matches!(msg, PreviewMsg::Audio(_)) {
            self.audio_queued.fetch_add(1, Ordering::Relaxed);
        }
        queue.push_back(msg);
        self.ready.notify_one();
    }

    fn note_popped(&self, msg: &PreviewMsg) {
        if matches!(msg, PreviewMsg::Audio(_)) {
            self.audio_queued.fetch_sub(1, Ordering::Relaxed);
        }
    }

    pub(super) fn try_recv(&self) -> Result<PreviewMsg, TryRecvError> {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(msg) = queue.pop_front() {
            self.note_popped(&msg);
            Ok(msg)
        } else if self.closed.load(Ordering::Acquire) {
            Err(TryRecvError::Disconnected)
        } else {
            Err(TryRecvError::Empty)
        }
    }

    pub(super) fn recv_timeout(&self, timeout: Duration) -> Result<PreviewMsg, RecvTimeoutError> {
        let deadline = Instant::now() + timeout;
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if let Some(msg) = queue.pop_front() {
                self.note_popped(&msg);
                return Ok(msg);
            }
            if self.closed.load(Ordering::Acquire) {
                return Err(RecvTimeoutError::Disconnected);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(RecvTimeoutError::Timeout);
            }
            let waited = self
                .ready
                .wait_timeout(queue, deadline.saturating_duration_since(now))
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            queue = waited.0;
        }
    }

    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.ready.notify_all();
    }

    fn take_buf(&self, capacity: usize) -> Vec<f32> {
        let mut pool = self
            .pool
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut buf = pool.pop().unwrap_or_default();
        buf.clear();
        if buf.capacity() < capacity {
            buf.reserve(capacity - buf.capacity());
        }
        buf
    }

    fn recycle(&self, mut buf: Vec<f32>) {
        if buf.capacity() == 0 {
            return;
        }
        buf.clear();
        let mut pool = self
            .pool
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if pool.len() < PREVIEW_AUDIO_CAP {
            pool.push(buf);
        }
    }
}

impl PreviewTx {
    pub(super) fn send(&self, msg: PreviewMsg) {
        self.bus.send(msg);
    }

    pub(super) fn close(&self) {
        self.bus.close();
    }

    pub(super) fn take_audio_buf(&self, capacity: usize) -> Vec<f32> {
        self.bus.take_buf(capacity)
    }

    pub(super) fn recycle_audio(&self, buf: Vec<f32>) {
        self.bus.recycle(buf);
    }
}

impl PreviewRx {
    pub(super) fn try_recv(&self) -> Result<PreviewMsg, TryRecvError> {
        self.bus.try_recv()
    }

    pub(super) fn recv_timeout(&self, timeout: Duration) -> Result<PreviewMsg, RecvTimeoutError> {
        self.bus.recv_timeout(timeout)
    }

    pub(super) fn push_front(&self, msg: PreviewMsg) {
        let mut queue = self
            .bus
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if matches!(msg, PreviewMsg::Audio(_)) {
            self.bus.audio_queued.fetch_add(1, Ordering::Relaxed);
        }
        queue.push_front(msg);
        self.bus.ready.notify_one();
    }

    pub(super) fn take_reset(&self) -> bool {
        let mut queue = self
            .bus
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if matches!(queue.front(), Some(PreviewMsg::Reset)) {
            if let Some(msg) = queue.pop_front() {
                self.bus.note_popped(&msg);
            }
            true
        } else {
            false
        }
    }

    pub(super) fn take_dropped(&self) -> usize {
        self.bus.dropped.swap(0, Ordering::Relaxed)
    }

    pub(super) fn recycle_audio(&self, buf: Vec<f32>) {
        self.bus.recycle(buf);
    }
}
