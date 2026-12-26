use std::sync::Arc;
use std::time::Duration;

use super::{BackgroundJob, VoiceApp};

impl VoiceApp {
    pub(super) fn ensure_heartbeat(&mut self) {
        if self.runtime.heartbeat {
            return;
        }
        let Some(waker) = self.waker.clone() else {
            return;
        };
        self.runtime.heartbeat = true;
        let pace = Arc::clone(&self.runtime.heartbeat_ms);
        std::thread::spawn(move || loop {
            let ms = pace.load(std::sync::atomic::Ordering::Relaxed).max(200);
            std::thread::sleep(Duration::from_millis(ms));
            waker.wake();
        });
    }

    pub(super) fn refresh_heartbeat_pace(&self) {
        let busy = self.runtime.recording
            || self.runtime.field_watch.is_some()
            || self.runtime.watch_arm.is_some()
            || self.learn.correction.is_some()
            || self.runtime.corrected_dirty
            || self.jobs.recorder.is_some()
            || self.jobs.job != BackgroundJob::Idle
            || self.runtime.hotkey_retry_at.is_some()
            || self.typing.live_draft.pending();
        let ms = if busy { 400 } else { 2_000 };
        self.runtime
            .heartbeat_ms
            .store(ms, std::sync::atomic::Ordering::Relaxed);
    }

    pub(super) fn schedule_indicator_pulse(&self) {
        let waker = self.waker.clone();
        let pulse = Arc::clone(&self.runtime.indicator_pulse);
        let generation = pulse.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        std::thread::spawn(move || loop {
            if pulse.load(std::sync::atomic::Ordering::Relaxed) != generation {
                return;
            }
            std::thread::sleep(Duration::from_millis(120));
            if pulse.load(std::sync::atomic::Ordering::Relaxed) != generation {
                return;
            }
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    pub(super) fn stop_indicator_pulse(&self) {
        self.runtime
            .indicator_pulse
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub(super) fn schedule_field_watch(&self) {
        let waker = self.waker.clone();
        let pulse = Arc::clone(&self.runtime.field_watch_pulse);
        let generation = pulse.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        std::thread::spawn(move || loop {
            if pulse.load(std::sync::atomic::Ordering::Relaxed) != generation {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
            if pulse.load(std::sync::atomic::Ordering::Relaxed) != generation {
                return;
            }
            if let Some(waker) = &waker {
                waker.wake();
            }
        });
    }

    pub(super) fn stop_field_watch_pulse(&self) {
        self.runtime
            .field_watch_pulse
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}
