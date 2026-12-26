use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Single-producer / single-consumer ring. The audio callback is the only
/// writer and the capture thread is the only reader, so neither side needs a
/// mutex on the hot path.
pub(in crate::capture) struct SpscRing {
    buf: Box<[UnsafeCell<f32>]>,
    mask: usize,
    write: AtomicUsize,
    read: AtomicUsize,
    dropped: AtomicUsize,
}

unsafe impl Send for SpscRing {}
unsafe impl Sync for SpscRing {}

impl SpscRing {
    pub(in crate::capture) fn with_capacity(min_capacity: usize) -> Self {
        let capacity = min_capacity.max(2).next_power_of_two();
        let mut buf = Vec::with_capacity(capacity);
        buf.resize_with(capacity, || UnsafeCell::new(0.0));
        Self {
            buf: buf.into_boxed_slice(),
            mask: capacity - 1,
            write: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
            dropped: AtomicUsize::new(0),
        }
    }

    pub(in crate::capture) fn push_slice(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let mut write = self.write.load(Ordering::Relaxed);
        let read = self.read.load(Ordering::Acquire);
        let capacity = self.mask + 1;
        let free = capacity.saturating_sub(write.wrapping_sub(read));
        let take = samples.len().min(free);
        let dropped = samples.len() - take;
        let mut remaining = &samples[..take];
        while !remaining.is_empty() {
            let index = write & self.mask;
            let contiguous = (capacity - index).min(remaining.len());
            unsafe {
                std::ptr::copy_nonoverlapping(
                    remaining.as_ptr(),
                    self.buf[index].get(),
                    contiguous,
                );
            }
            write = write.wrapping_add(contiguous);
            remaining = &remaining[contiguous..];
        }
        self.write.store(write, Ordering::Release);
        if dropped > 0 {
            self.dropped.fetch_add(dropped, Ordering::Relaxed);
        }
    }

    pub(in crate::capture) fn pop_into(&self, out: &mut Vec<f32>) {
        let mut read = self.read.load(Ordering::Relaxed);
        let write = self.write.load(Ordering::Acquire);
        let available = write.wrapping_sub(read);
        if available == 0 {
            return;
        }
        let capacity = self.mask + 1;
        out.reserve(available);
        let mut left = available;
        while left > 0 {
            let index = read & self.mask;
            let contiguous = (capacity - index).min(left);
            let start = out.len();
            out.resize(start + contiguous, 0.0);
            unsafe {
                std::ptr::copy_nonoverlapping(
                    self.buf[index].get(),
                    out[start..].as_mut_ptr(),
                    contiguous,
                );
            }
            read = read.wrapping_add(contiguous);
            left -= contiguous;
        }
        self.read.store(read, Ordering::Release);
    }

    pub(in crate::capture) fn take_dropped(&self) -> usize {
        self.dropped.swap(0, Ordering::Relaxed)
    }
}
