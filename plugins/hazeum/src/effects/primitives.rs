// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Real-time-safe delay lines, biquads, and SVF building blocks for stereo effects.

use std::f32::consts::PI;
use std::f64::consts::TAU as TAU64;

pub(crate) fn mix(dry: [f32; 2], wet: [f32; 2], amount: f32) -> [f32; 2] {
    [
        dry[0] + amount * (wet[0] - dry[0]),
        dry[1] + amount * (wet[1] - dry[1]),
    ]
}

pub(crate) fn audible(frame: [f32; 2]) -> bool {
    frame[0].abs().max(frame[1].abs()) > 1e-6
}

pub(crate) fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

pub(crate) fn allpass_coefficient(rate: f32, frequency: f32) -> f32 {
    let t = (PI * frequency.min(rate * 0.45) / rate).tan();
    (t - 1.0) / (t + 1.0)
}

pub(crate) struct Line {
    data: [Vec<f32>; 2],
    write: usize,
}

impl Line {
    pub(crate) fn new(max_samples: usize) -> Self {
        let len = max_samples.max(2) + 2;
        Self {
            data: [vec![0.0; len], vec![0.0; len]],
            write: 0,
        }
    }

    pub(crate) fn clear(&mut self) {
        for channel in &mut self.data {
            channel.fill(0.0);
        }
        self.write = 0;
    }

    pub(crate) fn push(&mut self, frame: [f32; 2]) {
        self.data[0][self.write] = frame[0];
        self.data[1][self.write] = frame[1];
        self.write = (self.write + 1) % self.data[0].len();
    }

    pub(crate) fn read(&self, channel: usize, delay: f32) -> f32 {
        let len = self.data[channel].len();
        let delay = delay.clamp(1.0, (len - 2) as f32);
        let whole = delay.floor() as usize;
        let frac = delay - whole as f32;
        let a = (self.write + len - whole) % len;
        let b = (a + len - 1) % len;
        let x0 = self.data[channel][a];
        let x1 = self.data[channel][b];
        x0 + (x1 - x0) * frac
    }
}

pub(crate) struct ReverbLine {
    data: Vec<f32>,
    index: usize,
    low: f32,
}

impl ReverbLine {
    pub(crate) fn new(length: usize) -> Self {
        Self {
            data: vec![0.0; length.max(1)],
            index: 0,
            low: 0.0,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.data.fill(0.0);
        self.index = 0;
        self.low = 0.0;
    }

    pub(crate) fn read(&mut self, damping: f32) -> f32 {
        let x = self.data[self.index];
        self.low += (1.0 - damping) * (x - self.low);
        self.low
    }

    pub(crate) fn push(&mut self, value: f32) {
        self.data[self.index] = value;
        self.index = (self.index + 1) % self.data.len();
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
}

impl Biquad {
    pub(crate) fn eq(rate: f32, frequency: f64, gain: f32, band: usize) -> Self {
        let rate = f64::from(rate);
        let w = TAU64 * frequency.min(rate * 0.4) / rate;
        let (sin, cos) = w.sin_cos();
        let a = 10.0_f64.powf(f64::from(gain) / 40.0);
        // RBJ low/high shelves and a fixed-Q bell.
        let (b, denominator) = if band == 1 {
            let alpha = sin / 1.6;
            (
                [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
                [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
            )
        } else {
            let beta = 2.0 * a.sqrt() * sin / 2.0_f64.sqrt();
            let plus = a + 1.0;
            let minus = a - 1.0;
            if band == 0 {
                (
                    [
                        a * (plus - minus * cos + beta),
                        2.0 * a * (minus - plus * cos),
                        a * (plus - minus * cos - beta),
                    ],
                    [
                        plus + minus * cos + beta,
                        -2.0 * (minus + plus * cos),
                        plus + minus * cos - beta,
                    ],
                )
            } else {
                (
                    [
                        a * (plus + minus * cos + beta),
                        -2.0 * a * (minus + plus * cos),
                        a * (plus + minus * cos - beta),
                    ],
                    [
                        plus - minus * cos + beta,
                        2.0 * (minus - plus * cos),
                        plus - minus * cos - beta,
                    ],
                )
            }
        };
        Self {
            b: b.map(|coefficient| (coefficient / denominator[0]) as f32),
            a: [
                (denominator[1] / denominator[0]) as f32,
                (denominator[2] / denominator[0]) as f32,
            ],
        }
    }

    pub(crate) fn smooth(&mut self, target: Self, step: f32) {
        for (current, target) in self.b.iter_mut().zip(target.b) {
            *current += step * (target - *current);
        }
        for (current, target) in self.a.iter_mut().zip(target.a) {
            *current += step * (target - *current);
        }
    }

    pub(crate) fn process(self, state: &mut [f32; 2], input: f32) -> f32 {
        let out = self.b[0] * input + state[0];
        state[0] = self.b[1] * input - self.a[0] * out + state[1];
        state[1] = self.b[2] * input - self.a[1] * out;
        out
    }
}

/// Compact 2-pole TPT SVF used by the post-rack FX filter and crossover bands.
#[derive(Clone, Copy, Default)]
pub(crate) struct FxSvf {
    ic1: f64,
    ic2: f64,
}

impl FxSvf {
    pub(crate) fn clear(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    /// Returns `(low, band, high)` for one sample.
    #[inline]
    pub(crate) fn step(&mut self, x: f64, g: f64, k: f64) -> (f64, f64, f64) {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let band = a1 * self.ic1 + a2 * v3;
        let low = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = (2.0 * band - self.ic1).clamp(-16.0, 16.0);
        self.ic2 = (2.0 * low - self.ic2).clamp(-16.0, 16.0);
        let high = x - k * band - low;
        (low, band, high)
    }
}
