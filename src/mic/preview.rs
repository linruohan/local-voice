use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::TryRecvError;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::PREVIEW_AUDIO_CAP;

/// Only small streaming blocks belong in the reuse pool. Larger buffers are
/// preview snapshots (up to several seconds of audio); pooling them would keep
/// hundreds of KB each alive long after the preview was discarded.
const MAX_POOLED_SAMPLES: usize = 1_024;

/// Shared wake-up signal for the recognition worker. Both the request queue
/// and the preview bus bump the epoch and notify the condvar, so the worker
/// sleeps until real work arrives instead of polling on a timer.
#[derive(Default)]
pub(super) struct Wake {
    epoch: Mutex<u64>,
    ready: Condvar,
    closed: AtomicBool,
}

impl Wake {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub(super) fn notify(&self) {
        let mut epoch = self
            .epoch
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *epoch = epoch.wrapping_add(1);
        self.ready.notify_all();
    }

    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.notify();
    }

    pub(super) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub(super) fn epoch(&self) -> u64 {
        *self
            .epoch
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn wait(&self, seen: u64, timeout: Option<Duration>) {
        let epoch = self
            .epoch
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *epoch != seen || self.closed.load(Ordering::Acquire) {
            return;
        }
        match timeout {
            Some(timeout) => drop(self.ready.wait_timeout(epoch, timeout)),
            None => drop(self.ready.wait(epoch)),
        }
    }
}

pub(super) enum PreviewMsg {
    Snapshot(Vec<f32>),
    Audio(Vec<f32>),
    Reset,
}

pub(super) struct PreviewBus {
    pub(super) queue: Mutex<VecDeque<PreviewMsg>>,
    pub(super) closed: AtomicBool,
    pub(super) dropped: AtomicUsize,
    audio_queued: AtomicUsize,
    pool: Mutex<Vec<Vec<f32>>>,
    wake: Arc<Wake>,
}

#[derive(Clone)]
pub(super) struct PreviewTx {
    pub(super) bus: Arc<PreviewBus>,
}

pub(super) struct PreviewRx {
    pub(super) bus: Arc<PreviewBus>,
}

impl PreviewBus {
    #[cfg(test)]
    pub(super) fn pair() -> (PreviewTx, PreviewRx) {
        Self::pair_with_wake(Wake::new())
    }

    pub(super) fn pair_with_wake(wake: Arc<Wake>) -> (PreviewTx, PreviewRx) {
        let bus = Arc::new(Self {
            queue: Mutex::new(VecDeque::new()),
            closed: AtomicBool::new(false),
            dropped: AtomicUsize::new(0),
            audio_queued: AtomicUsize::new(0),
            pool: Mutex::new(Vec::new()),
            wake,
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
        drop(queue);
        self.wake.notify();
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

    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.wake.close();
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
        if buf.capacity() == 0 || buf.capacity() > MAX_POOLED_SAMPLES {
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

    pub(super) fn wake(&self) -> Arc<Wake> {
        Arc::clone(&self.bus.wake)
    }
}
