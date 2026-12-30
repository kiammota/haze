// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Lock-free output tap. The audio thread writes only while a view subscribes.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

pub const WINDOW: usize = 1024;
pub const HOP: u64 = 512;
const CAPACITY: usize = 8192;

pub struct Scope {
    frames: Box<[AtomicU64]>,
    position: AtomicU64,
    generation: AtomicU64,
    readers: AtomicUsize,
    audible: AtomicBool,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            frames: (0..CAPACITY).map(|_| AtomicU64::new(0)).collect(),
            position: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            readers: AtomicUsize::new(0),
            audible: AtomicBool::new(false),
        }
    }
}

impl Scope {
    pub fn subscribe(&self) {
        self.readers.fetch_add(1, Ordering::Relaxed);
    }

    pub fn unsubscribe(&self) {
        if self.readers.fetch_sub(1, Ordering::Relaxed) == 1 {
            self.audible.store(false, Ordering::Relaxed);
        }
    }

    pub fn active(&self) -> bool {
        self.readers.load(Ordering::Relaxed) != 0
    }

    pub fn reset(&self) {
        self.position.store(0, Ordering::Release);
        self.audible.store(false, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn position(&self) -> u64 {
        self.position.load(Ordering::Acquire)
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn audible(&self) -> bool {
        self.audible.load(Ordering::Relaxed)
    }

    pub fn write(&self, left: &[f32], right: &[f32]) {
        let audible = left.iter().chain(right).any(|sample| sample.abs() > 1e-7);
        self.audible.store(audible, Ordering::Relaxed);
        let mut pos = self.position.load(Ordering::Relaxed);
        for (&l, &r) in left.iter().zip(right) {
            self.frames[pos as usize % CAPACITY].store(
                (u64::from(l.to_bits()) << 32) | u64::from(r.to_bits()),
                Ordering::Relaxed,
            );
            pos += 1;
        }
        self.position.store(pos, Ordering::Release);
    }

    /// Copy a complete stereo window ending at an absolute frame position.
    pub fn snapshot(&self, end: u64, output: &mut [[f32; WINDOW]; 2]) -> bool {
        let current = self.position();
        if end < WINDOW as u64 || end > current || current - end + WINDOW as u64 > CAPACITY as u64 {
            return false;
        }
        let [left, right] = output;
        for (i, (left, right)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let frame = self.frames[(end as usize - WINDOW + i) % CAPACITY].load(Ordering::Relaxed);
            *left = f32::from_bits((frame >> 32) as u32);
            *right = f32::from_bits(frame as u32);
        }
        let after = self.position();
        after >= end && after - end + WINDOW as u64 <= CAPACITY as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_snapshots_wrap_and_reject_expired_windows() {
        let scope = Scope::default();
        scope.subscribe();
        assert!(scope.active());
        let left: Vec<_> = (0..CAPACITY + 2048).map(|i| i as f32).collect();
        let right: Vec<_> = left.iter().map(|x| -*x).collect();
        scope.write(&left, &right);
        assert!(scope.audible());
        let mut out = [[0.0; WINDOW]; 2];
        assert!(!scope.snapshot(WINDOW as u64, &mut out));
        assert!(scope.snapshot(scope.position(), &mut out));
        assert_eq!(out[0][0], left[left.len() - WINDOW]);
        assert_eq!(out[1][WINDOW - 1], -left[left.len() - 1]);
        scope.reset();
        assert!(!scope.audible());
        assert_eq!(scope.position(), 0);
        assert_eq!(scope.generation(), 1);
        scope.unsubscribe();
        assert!(!scope.active());
    }
}
