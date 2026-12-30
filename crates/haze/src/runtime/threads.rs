// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Lightweight supervision for short-lived and auxiliary runtime threads.
//!
//! Real-time audio threads are owned exclusively by `engine` / `mix_threads` and are never
//! routed through this module. This supervisor tracks non-real-time runtime helper tasks
//! (such as Linux sound-server healing) with explicit OS thread names, panic containment,
//! and zero-lock atomic counters for diagnostics.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
#[cfg(any(target_os = "linux", test))]
use std::time::Instant;

/// Snapshot of runtime-supervised background thread activity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ThreadStats {
    pub active: usize,
    pub spawned: u64,
    pub completed: u64,
    pub panicked: u64,
    pub last_task_us: u64,
}

#[derive(Default)]
struct Counters {
    active: AtomicUsize,
    spawned: AtomicU64,
    completed: AtomicU64,
    panicked: AtomicU64,
    last_task_us: AtomicU64,
}

/// Spawns and accounts for non-real-time runtime helper threads without introducing locks.
#[derive(Clone, Default)]
pub(crate) struct ThreadSupervisor {
    counters: Arc<Counters>,
}

impl ThreadSupervisor {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Spawns a named, panic-isolated background task.
    /// Returns `true` if the OS thread was created.
    #[cfg(any(target_os = "linux", test))]
    pub(crate) fn spawn_task<F>(&self, name: &'static str, task: F) -> bool
    where
        F: FnOnce() + Send + 'static,
    {
        let counters = self.counters.clone();
        self.counters.active.fetch_add(1, Ordering::AcqRel);
        self.counters.spawned.fetch_add(1, Ordering::Relaxed);

        let result = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                let started = Instant::now();
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
                let elapsed_us = started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
                counters.last_task_us.store(elapsed_us, Ordering::Relaxed);
                if outcome.is_err() {
                    counters.panicked.fetch_add(1, Ordering::Relaxed);
                    eprintln!("Haze runtime helper thread '{name}' panicked");
                } else {
                    counters.completed.fetch_add(1, Ordering::Relaxed);
                }
                counters.active.fetch_sub(1, Ordering::AcqRel);
            });

        if result.is_err() {
            self.counters.active.fetch_sub(1, Ordering::AcqRel);
            return false;
        }
        true
    }

    /// Returns a lock-free snapshot of supervised thread counters.
    pub(crate) fn stats(&self) -> ThreadStats {
        ThreadStats {
            active: self.counters.active.load(Ordering::Acquire),
            spawned: self.counters.spawned.load(Ordering::Relaxed),
            completed: self.counters.completed.load(Ordering::Relaxed),
            panicked: self.counters.panicked.load(Ordering::Relaxed),
            last_task_us: self.counters.last_task_us.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::time::Duration;

    #[test]
    fn tracks_spawn_completion_and_panic_isolation() {
        let supervisor = ThreadSupervisor::new();
        let gate = Arc::new(Barrier::new(2));
        let gate_worker = gate.clone();

        assert!(supervisor.spawn_task("test-ok", move || {
            gate_worker.wait();
        }));
        assert_eq!(supervisor.stats().active, 1);
        gate.wait();

        for _ in 0..200 {
            if supervisor.stats().completed == 1 && supervisor.stats().active == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let s = supervisor.stats();
        assert_eq!(s.spawned, 1);
        assert_eq!(s.completed, 1);
        assert_eq!(s.panicked, 0);
        assert_eq!(s.active, 0);

        assert!(supervisor.spawn_task("test-panic", || {
            panic!("intentional test panic");
        }));
        for _ in 0..200 {
            if supervisor.stats().panicked == 1 && supervisor.stats().active == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let s = supervisor.stats();
        assert_eq!(s.spawned, 2);
        assert_eq!(s.completed, 1);
        assert_eq!(s.panicked, 1);
        assert_eq!(s.active, 0);
    }
}
