// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The stream slot is shared by the realtime feeder and the control thread.
//! On Linux a priority-inheritance mutex prevents a preempted control thread
//! from indefinitely delaying a realtime feeder. Other platforms, or Linux
//! systems without PI mutex support, use the standard mutex.

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LockResult, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// Maximum observed durations for this transport's stream-slot operations.
#[derive(Default)]
pub struct SlotTiming {
    priority_inheritance: AtomicBool,
    feeder_wait_ns: AtomicU64,
    feeder_hold_ns: AtomicU64,
    control_hold_ns: AtomicU64,
}

/// Slot timings in nanoseconds. Feeder hold includes rendering, while control
/// hold includes edits and state transfers between engines.
#[derive(Clone, Copy, Debug, Default)]
pub struct SlotTimingSnapshot {
    pub priority_inheritance: bool,
    pub feeder_wait_ns: u64,
    pub feeder_hold_ns: u64,
    pub control_hold_ns: u64,
}

impl SlotTiming {
    pub fn snapshot(&self, reset: bool) -> SlotTimingSnapshot {
        let read = |value: &AtomicU64| {
            if reset {
                value.swap(0, Ordering::Relaxed)
            } else {
                value.load(Ordering::Relaxed)
            }
        };
        SlotTimingSnapshot {
            priority_inheritance: self.priority_inheritance.load(Ordering::Relaxed),
            feeder_wait_ns: read(&self.feeder_wait_ns),
            feeder_hold_ns: read(&self.feeder_hold_ns),
            control_hold_ns: read(&self.control_hold_ns),
        }
    }
}

enum Inner<T> {
    #[cfg(target_os = "linux")]
    Priority(priority::PriorityMutex<T>),
    Standard(Mutex<T>),
}

/// Serializes the ownership transfer of a stream's live engine.
pub(super) struct SlotLock<T> {
    inner: Inner<T>,
    timing: Arc<SlotTiming>,
}

enum InnerGuard<'a, T> {
    #[cfg(target_os = "linux")]
    Priority(priority::PriorityGuard<'a, T>),
    Standard(MutexGuard<'a, T>),
}

pub(super) struct SlotGuard<'a, T> {
    inner: InnerGuard<'a, T>,
    timing: &'a SlotTiming,
    feeder: bool,
    acquired: Instant,
}

impl<T> SlotLock<T> {
    pub(super) fn new(value: T, timing: Arc<SlotTiming>) -> Self {
        #[cfg(target_os = "linux")]
        let inner = match priority::PriorityMutex::new(value) {
            Ok(lock) => Inner::Priority(lock),
            Err(value) => Inner::Standard(Mutex::new(value)),
        };
        #[cfg(not(target_os = "linux"))]
        let inner = Inner::Standard(Mutex::new(value));
        #[cfg(target_os = "linux")]
        timing
            .priority_inheritance
            .store(matches!(&inner, Inner::Priority(_)), Ordering::Relaxed);
        Self { inner, timing }
    }

    pub(super) fn lock(&self) -> LockResult<SlotGuard<'_, T>> {
        self.lock_as(false)
    }

    pub(super) fn lock_feeder(&self) -> LockResult<SlotGuard<'_, T>> {
        self.lock_as(true)
    }

    fn lock_as(&self, feeder: bool) -> LockResult<SlotGuard<'_, T>> {
        let before = Instant::now();
        let result = match &self.inner {
            #[cfg(target_os = "linux")]
            Inner::Priority(lock) => lock
                .lock()
                .map(InnerGuard::Priority)
                .map_err(|e| InnerGuard::Priority(e.into_inner())),
            Inner::Standard(lock) => lock
                .lock()
                .map(InnerGuard::Standard)
                .map_err(|e| InnerGuard::Standard(e.into_inner())),
        };
        let acquired = Instant::now();
        if feeder {
            self.timing
                .feeder_wait_ns
                .fetch_max(nanos(acquired.duration_since(before)), Ordering::Relaxed);
        }
        let (inner, poisoned) = match result {
            Ok(guard) => (guard, false),
            Err(guard) => (guard, true),
        };
        let guard = SlotGuard {
            inner,
            timing: &self.timing,
            feeder,
            acquired,
        };
        if poisoned {
            Err(PoisonError::new(guard))
        } else {
            Ok(guard)
        }
    }
}

fn nanos(duration: std::time::Duration) -> u64 {
    duration.as_nanos().min(u128::from(u64::MAX)) as u64
}

impl<T> Deref for SlotGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        match &self.inner {
            #[cfg(target_os = "linux")]
            InnerGuard::Priority(guard) => guard,
            InnerGuard::Standard(guard) => guard,
        }
    }
}

impl<T> DerefMut for SlotGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        match &mut self.inner {
            #[cfg(target_os = "linux")]
            InnerGuard::Priority(guard) => guard,
            InnerGuard::Standard(guard) => guard,
        }
    }
}

impl<T> Drop for SlotGuard<'_, T> {
    fn drop(&mut self) {
        let hold = nanos(self.acquired.elapsed());
        let max = if self.feeder {
            &self.timing.feeder_hold_ns
        } else {
            &self.timing.control_hold_ns
        };
        max.fetch_max(hold, Ordering::Relaxed);
    }
}

#[cfg(target_os = "linux")]
mod priority {
    use std::cell::UnsafeCell;
    use std::marker::PhantomData;
    use std::mem::MaybeUninit;
    use std::ops::{Deref, DerefMut};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{LockResult, MutexGuard, PoisonError};

    /// The initialized pthread mutex stays at a stable heap address until
    /// destroyed. The protected value is accessed only while that mutex is held.
    pub(super) struct PriorityMutex<T> {
        mutex: Box<UnsafeCell<MaybeUninit<libc::pthread_mutex_t>>>,
        value: UnsafeCell<T>,
        poisoned: AtomicBool,
    }

    // SAFETY: the pthread mutex serializes access to value, just as Mutex does.
    unsafe impl<T: Send> Sync for PriorityMutex<T> {}

    impl<T> PriorityMutex<T> {
        pub(super) fn new(value: T) -> Result<Self, T> {
            let mutex = Box::new(UnsafeCell::new(
                MaybeUninit::<libc::pthread_mutex_t>::uninit(),
            ));
            let mut attr = MaybeUninit::<libc::pthread_mutexattr_t>::uninit();
            // SAFETY: attr and mutex point to uninitialized storage of the correct type.
            let initialized = unsafe {
                if libc::pthread_mutexattr_init(attr.as_mut_ptr()) != 0 {
                    false
                } else {
                    let protocol = libc::pthread_mutexattr_setprotocol(
                        attr.as_mut_ptr(),
                        libc::PTHREAD_PRIO_INHERIT,
                    );
                    let result = protocol == 0
                        && libc::pthread_mutex_init((*mutex.get()).as_mut_ptr(), attr.as_ptr())
                            == 0;
                    libc::pthread_mutexattr_destroy(attr.as_mut_ptr());
                    result
                }
            };
            if !initialized {
                return Err(value);
            }
            Ok(Self {
                mutex,
                value: UnsafeCell::new(value),
                poisoned: AtomicBool::new(false),
            })
        }

        pub(super) fn lock(&self) -> LockResult<PriorityGuard<'_, T>> {
            // SAFETY: the mutex was initialized at its permanent address and
            // cannot be destroyed while self is borrowed.
            let status = unsafe { libc::pthread_mutex_lock((*self.mutex.get()).as_mut_ptr()) };
            assert_eq!(status, 0, "locking the stream's PI mutex failed");
            let guard = PriorityGuard {
                lock: self,
                was_panicking: std::thread::panicking(),
                not_send: PhantomData,
            };
            if self.poisoned.load(Ordering::Acquire) {
                Err(PoisonError::new(guard))
            } else {
                Ok(guard)
            }
        }
    }

    impl<T> Drop for PriorityMutex<T> {
        fn drop(&mut self) {
            // SAFETY: no guard can outlive the mutex.
            unsafe {
                libc::pthread_mutex_destroy((*self.mutex.get()).as_mut_ptr());
            }
        }
    }

    pub(super) struct PriorityGuard<'a, T> {
        lock: &'a PriorityMutex<T>,
        was_panicking: bool,
        // Like std::sync::MutexGuard, this must be unlocked on the owning thread.
        not_send: PhantomData<MutexGuard<'a, T>>,
    }

    impl<T> Deref for PriorityGuard<'_, T> {
        type Target = T;
        fn deref(&self) -> &T {
            // SAFETY: this guard owns the mutex.
            unsafe { &*self.lock.value.get() }
        }
    }

    impl<T> DerefMut for PriorityGuard<'_, T> {
        fn deref_mut(&mut self) -> &mut T {
            // SAFETY: this guard is the unique owner of the mutex.
            unsafe { &mut *self.lock.value.get() }
        }
    }

    impl<T> Drop for PriorityGuard<'_, T> {
        fn drop(&mut self) {
            if !self.was_panicking && std::thread::panicking() {
                self.lock.poisoned.store(true, Ordering::Release);
            }
            // SAFETY: the guard cannot move between threads and owns the mutex.
            unsafe {
                libc::pthread_mutex_unlock((*self.lock.mutex.get()).as_mut_ptr());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_control_and_feeder_and_records_contention() {
        let lock = Arc::new(SlotLock::new(0usize, Arc::default()));
        let held = lock.lock().unwrap();
        let (started, ready) = std::sync::mpsc::channel();
        let thread_lock = lock.clone();
        let thread = std::thread::spawn(move || {
            started.send(()).unwrap();
            *thread_lock.lock_feeder().unwrap() += 1;
        });
        ready.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        drop(held);
        thread.join().unwrap();
        assert_eq!(*lock.lock().unwrap(), 1);
        let timing = lock.timing.snapshot(false);
        assert!(timing.feeder_wait_ns > 0 && timing.control_hold_ns > 0);
        assert!(lock.timing.snapshot(true).feeder_hold_ns > 0);
        assert_eq!(lock.timing.snapshot(false).feeder_wait_ns, 0);
    }

    #[test]
    fn preserves_poisoning_after_a_control_panic() {
        let lock = Arc::new(SlotLock::new(0, Arc::default()));
        let other = lock.clone();
        assert!(
            std::thread::spawn(move || {
                let _guard = other.lock().unwrap();
                panic!("test");
            })
            .join()
            .is_err()
        );
        assert!(lock.lock_feeder().is_err());
    }
}
