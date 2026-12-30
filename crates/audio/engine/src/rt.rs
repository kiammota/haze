// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Real-time audio thread boundaries, non-allocating scratch storage, and deferred reclamation.
//!
//! Rather than relying solely on comments or runtime discipline, this module provides structural
//! building blocks that make real-time-unsafe operations harder to express on the audio path:
//! - [`ControlToken`] is a zero-sized capability proof acquired only off the audio thread; control
//!   operations can require `&ControlToken` so calling them from a render path fails loudly.
//! - [`FixedCopyVec`] is a fixed-capacity, `Copy`-only scratch vector allocated once on the control
//!   thread whose `try_push` can never trigger `realloc()` or run a `Drop` destructor on the audio
//!   thread.
//! - [`RetireRing`] and [`DeferredDropQueue`] transfer heap-backed resources off the audio thread
//!   without blocking or allocating. Crucially, on saturation both return `Err(item)` back to the
//!   caller instead of silently dropping the resource on the audio thread.

use std::any::Any;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};

use crossbeam_queue::ArrayQueue;

use crate::parallel::on_audio_thread;

/// Asserts in debug/test builds that the caller is NOT running on the real-time audio thread
/// or a parallel render worker.
#[inline]
pub fn assert_control_thread(operation: &str) {
    debug_assert!(
        !on_audio_thread(),
        "control-thread operation `{operation}` called on the real-time audio thread"
    );
}

/// Asserts in debug/test builds that the caller IS running inside an active audio scope.
#[inline]
pub fn assert_audio_thread(operation: &str) {
    debug_assert!(
        on_audio_thread(),
        "real-time operation `{operation}` called outside an audio scope"
    );
}

/// Zero-sized capability token proving execution is currently off the real-time audio thread.
///
/// Control-plane helpers that allocate, lock, or drop heavy resources can accept `&ControlToken`
/// so real-time callers cannot invoke them accidentally.
#[derive(Debug, Clone, Copy)]
pub struct ControlToken(());

impl ControlToken {
    /// Acquires a control-thread capability token, asserting in debug/test builds that the caller
    /// is not inside an active [`crate::parallel::AudioScope`].
    #[inline]
    pub fn acquire(operation: &str) -> Self {
        assert_control_thread(operation);
        Self(())
    }
}

/// Fixed-capacity, non-allocating scratch vector for `Copy` elements on the real-time audio thread.
///
/// Storage is allocated once via [`FixedCopyVec::with_capacity`] on the control thread. On the
/// audio thread, [`FixedCopyVec::try_push`] never reallocates and [`FixedCopyVec::clear`] never
/// runs non-trivial destructors (`T: Copy`). If saturated, `try_push` returns `Err(value)` and
/// increments an internal overflow counter instead of calling the allocator.
#[derive(Debug, Clone)]
pub struct FixedCopyVec<T: Copy> {
    buf: Vec<T>,
    overflows: u64,
}

impl<T: Copy> FixedCopyVec<T> {
    /// Allocates fixed storage for up to `capacity` elements on the control thread.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
            overflows: 0,
        }
    }

    /// Pushes `value` if capacity remains; never allocates. Returns `Err(value)` on saturation.
    #[inline]
    pub fn try_push(&mut self, value: T) -> Result<(), T> {
        if self.buf.len() < self.buf.capacity() {
            self.buf.push(value);
            Ok(())
        } else {
            self.overflows = self.overflows.saturating_add(1);
            Err(value)
        }
    }

    /// Clears all elements in O(1) without deallocating or running destructors (`T: Copy`).
    #[inline]
    pub fn clear(&mut self) {
        self.buf.clear();
    }

    /// Maximum number of elements this buffer can hold without allocating.
    #[inline]
    pub fn capacity(&self) -> usize {
        self.buf.capacity()
    }

    /// Number of `try_push` calls rejected because the fixed capacity was full.
    #[inline]
    pub fn overflows(&self) -> u64 {
        self.overflows
    }

    /// Resets the saturation overflow counter.
    #[inline]
    pub fn reset_overflows(&mut self) {
        self.overflows = 0;
    }

    /// Returns the occupied elements as a shared slice.
    #[inline]
    pub fn as_slice(&self) -> &[T] {
        &self.buf
    }

    /// Returns the occupied elements as a mutable slice.
    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.buf
    }
}

impl<T: Copy> Default for FixedCopyVec<T> {
    fn default() -> Self {
        Self {
            buf: Vec::new(),
            overflows: 0,
        }
    }
}

impl<T: Copy> Deref for FixedCopyVec<T> {
    type Target = [T];

    #[inline]
    fn deref(&self) -> &[T] {
        &self.buf
    }
}

impl<T: Copy> DerefMut for FixedCopyVec<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.buf
    }
}

/// Typed, bounded, lock-free reclamation ring for deferring heavy `Drop` work off the audio thread.
///
/// Unlike type-erased queues, `RetireRing<T>` requires no `Box::new` allocation to retire `T`.
/// When saturated, [`RetireRing::try_retire`] returns `Err(item)` back to the caller so the caller
/// can retain `item` in a pre-allocated slot and retry on a later tick instead of dropping it on
/// the real-time audio thread.
pub struct RetireRing<T: Send> {
    queue: ArrayQueue<T>,
    overflows: AtomicU64,
}

impl<T: Send> RetireRing<T> {
    /// Creates a reclamation ring with fixed capacity `cap` (allocated once on the control thread).
    pub fn new(cap: usize) -> Self {
        Self {
            queue: ArrayQueue::new(cap.max(1)),
            overflows: AtomicU64::new(0),
        }
    }

    /// Enqueues `item` to be dropped on the control thread (O(1), wait-free, zero allocations).
    ///
    /// On saturation, returns `Err(item)` **without dropping `item`**, preserving the guarantee
    /// that deallocation never happens on the audio thread.
    #[inline]
    pub fn try_retire(&self, item: T) -> Result<(), T> {
        match self.queue.push(item) {
            Ok(()) => Ok(()),
            Err(item) => {
                self.overflows.fetch_add(1, Ordering::Relaxed);
                Err(item)
            }
        }
    }

    /// Drains and drops all queued items, requiring a [`ControlToken`] proof.
    pub fn drain(&self, _control: &ControlToken) -> usize {
        let mut count = 0;
        while let Some(item) = self.queue.pop() {
            drop(item);
            count += 1;
        }
        count
    }

    /// Convenience wrapper that acquires a [`ControlToken`] and drains all queued items.
    pub fn drain_on_control(&self) -> usize {
        let token = ControlToken::acquire("RetireRing::drain_on_control");
        self.drain(&token)
    }

    /// Fixed capacity of the ring.
    #[inline]
    pub fn capacity(&self) -> usize {
        self.queue.capacity()
    }

    /// Current number of retired items waiting to be dropped off the audio thread.
    #[inline]
    pub fn len(&self) -> usize {
        self.queue.len()
    }

    /// Whether the ring currently holds no retired items.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Number of times `try_retire` encountered a full ring.
    #[inline]
    pub fn overflows(&self) -> u64 {
        self.overflows.load(Ordering::Relaxed)
    }
}

/// Bounded, lock-free heterogeneous reclamation queue for pre-boxed resources (`Box<dyn Any + Send>`).
///
/// Built on [`RetireRing`]: callers must pre-box items on the control thread and pass them via
/// [`DeferredDropQueue::try_defer_boxed`]. On saturation, ownership is returned in `Err(boxed)` so
/// the audio thread never drops the resource inline.
pub struct DeferredDropQueue {
    ring: RetireRing<Box<dyn Any + Send>>,
}

impl DeferredDropQueue {
    /// Creates a queue with fixed capacity `cap` (allocated once on the control thread).
    pub fn new(cap: usize) -> Self {
        Self {
            ring: RetireRing::new(cap),
        }
    }

    /// Defers dropping a pre-boxed resource until the control thread drains the queue.
    ///
    /// Returns `Err(boxed)` without dropping `boxed` if the queue is saturated.
    #[inline]
    pub fn try_defer_boxed(&self, boxed: Box<dyn Any + Send>) -> Result<(), Box<dyn Any + Send>> {
        self.ring.try_retire(boxed)
    }

    /// Drains and drops all queued resources using an explicit [`ControlToken`].
    pub fn drain_with(&self, control: &ControlToken) -> usize {
        self.ring.drain(control)
    }

    /// Drains and drops all queued resources on the control thread. Returns how many were dropped.
    pub fn drain(&self) -> usize {
        let token = ControlToken::acquire("DeferredDropQueue::drain");
        self.ring.drain(&token)
    }

    /// Fixed capacity of the queue.
    #[inline]
    pub fn capacity(&self) -> usize {
        self.ring.capacity()
    }

    /// Current number of retired items waiting to be dropped off the audio thread.
    #[inline]
    pub fn len(&self) -> usize {
        self.ring.len()
    }

    /// Whether the queue currently holds no retired items.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.ring.is_empty()
    }

    /// Number of items that could not be enqueued because the queue was full.
    #[inline]
    pub fn overflows(&self) -> u64 {
        self.ring.overflows()
    }
}

impl Default for DeferredDropQueue {
    fn default() -> Self {
        Self::new(64)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use super::*;

    struct DropCounter(Arc<AtomicUsize>);
    impl Drop for DropCounter {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn fixed_copy_vec_never_grows_past_capacity_and_tracks_overflows() {
        let mut v = FixedCopyVec::with_capacity(2);
        let initial_cap = v.capacity();
        assert_eq!(v.try_push(10u32), Ok(()));
        assert_eq!(v.try_push(20u32), Ok(()));
        assert_eq!(v.try_push(30u32), Err(30u32));
        assert_eq!(v.as_slice(), &[10, 20]);
        assert_eq!(v.capacity(), initial_cap);
        assert_eq!(v.overflows(), 1);
        v.clear();
        assert!(v.is_empty());
        assert_eq!(v.try_push(40u32), Ok(()));
        assert_eq!(v.as_slice(), &[40]);
    }

    #[test]
    fn retire_ring_delays_drop_and_returns_item_on_saturation_without_dropping() {
        let drops = Arc::new(AtomicUsize::new(0));
        let ring = RetireRing::new(1);
        assert!(ring.try_retire(DropCounter(drops.clone())).is_ok());
        assert_eq!(drops.load(Ordering::Relaxed), 0);

        let rejected = ring.try_retire(DropCounter(drops.clone()));
        assert!(
            rejected.is_err(),
            "saturated ring must return item back to caller"
        );
        assert_eq!(
            drops.load(Ordering::Relaxed),
            0,
            "saturation must not drop item inline"
        );
        assert_eq!(ring.overflows(), 1);

        let token = ControlToken::acquire("test");
        assert_eq!(ring.drain(&token), 1);
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        // Dropping the returned item off the audio thread now increments drops to 2.
        drop(rejected);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn deferred_drop_queue_delays_deallocation_until_control_drain() {
        let drops = Arc::new(AtomicUsize::new(0));
        let queue = DeferredDropQueue::new(4);
        let item: Box<dyn Any + Send> = Box::new(DropCounter(drops.clone()));
        assert!(queue.try_defer_boxed(item).is_ok());
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        assert_eq!(queue.len(), 1);

        assert_eq!(queue.drain(), 1);
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        assert!(queue.is_empty());
    }

    #[test]
    fn deferred_drop_queue_preserves_ownership_on_overflow() {
        let drops = Arc::new(AtomicUsize::new(0));
        let queue = DeferredDropQueue::new(1);
        assert!(
            queue
                .try_defer_boxed(Box::new(DropCounter(drops.clone())))
                .is_ok()
        );
        let overflowed = queue.try_defer_boxed(Box::new(DropCounter(drops.clone())));
        assert!(overflowed.is_err());
        assert_eq!(
            drops.load(Ordering::Relaxed),
            0,
            "overflow must not drop on audio thread"
        );
        assert_eq!(queue.overflows(), 1);
        assert_eq!(queue.drain(), 1);
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        drop(overflowed);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }
}
