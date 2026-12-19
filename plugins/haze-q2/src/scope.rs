// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Stereo input and output for the editor's spectrum analyzer.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

pub const SIZE: usize = 2048;

pub struct Scope {
    frames: [[AtomicU64; 2]; SIZE],
    activity: [AtomicU32; dsp::parametric::MAX_BANDS],
    pub position: AtomicU64,
    pub rate: AtomicU32,
    pub phase: AtomicU32,
    pub readers: AtomicUsize,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            frames: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU64::new(0))),
            activity: std::array::from_fn(|_| AtomicU32::new(0)),
            position: AtomicU64::new(0),
            rate: AtomicU32::new(48000.0_f32.to_bits()),
            phase: AtomicU32::new(0),
            readers: AtomicUsize::new(0),
        }
    }
}

impl Scope {
    pub fn set_activity(&self, band: usize, db: f32) {
        self.activity[band].store(db.to_bits(), Ordering::Relaxed);
    }

    pub fn activity(&self, band: usize) -> f32 {
        f32::from_bits(self.activity[band].load(Ordering::Relaxed))
    }

    pub fn active(&self) -> bool {
        self.readers.load(Ordering::Relaxed) != 0
    }

    pub fn push(&self, input: [f32; 2], output: [f32; 2]) {
        let n = self.position.load(Ordering::Relaxed);
        let frame = &self.frames[n as usize % SIZE];
        for (dst, signal) in frame.iter().zip([input, output]) {
            dst.store((u64::from(signal[0].to_bits()) << 32) | u64::from(signal[1].to_bits()), Ordering::Relaxed);
        }
        self.position.store(n.wrapping_add(1), Ordering::Release);
    }

    pub fn snapshot(&self) -> [[f32; SIZE]; 4] {
        let end = self.position.load(Ordering::Acquire);
        let mut out = [[0.0; SIZE]; 4];
        for i in 0..SIZE {
            let distance = (SIZE - i) as u64;
            if end < distance {
                continue;
            }
            let frame = &self.frames[(end - distance) as usize % SIZE];
            for (pair, target) in frame.iter().zip([0, 2]) {
                let v = pair.load(Ordering::Relaxed);
                out[target][i] = f32::from_bits((v >> 32) as u32);
                out[target + 1][i] = f32::from_bits(v as u32);
            }
        }
        out
    }
}
