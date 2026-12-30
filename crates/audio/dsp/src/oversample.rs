// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Linear-phase, polyphase half-band interpolation and decimation.
//!
//! A stage contributes 32 input-rate samples of round-trip latency. Coefficients
//! are prepared outside the audio callback and shared by independent channels.

use std::f64::consts::PI;

const ODD: usize = 32;
const TAPS: usize = 65;
pub const LATENCY: usize = 32;

#[derive(Clone, Debug)]
pub struct HalfBandKernel {
    odd: [f32; ODD],
}

impl Default for HalfBandKernel {
    fn default() -> Self {
        // Blackman-windowed sinc at one quarter of the high sample rate.
        // All even taps except the centre are exactly zero.
        let mut odd = std::array::from_fn::<_, ODD, _>(|i| {
            let n = 2 * i + 1;
            let x = n as f64 - 32.0;
            let window = 0.42 - 0.5 * (2.0 * PI * n as f64 / 64.0).cos()
                + 0.08 * (4.0 * PI * n as f64 / 64.0).cos();
            (0.5 * PI * x).sin() / (PI * x) * window
        });
        // The centre is 0.5. Normalize the odd phase to the remaining 0.5
        // so both interpolation phases and the decimator pass DC at unity.
        let scale = 0.5 / odd.iter().sum::<f64>();
        for v in &mut odd {
            *v *= scale;
        }
        Self {
            odd: odd.map(|v| v as f32),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct History<const N: usize> {
    // Mirrored storage makes the newest-to-oldest window contiguous.
    samples: [[f32; N]; 2],
    pos: usize,
}

impl<const N: usize> Default for History<N> {
    fn default() -> Self {
        Self {
            samples: [[0.0; N]; 2],
            pos: 0,
        }
    }
}

impl<const N: usize> History<N> {
    #[inline]
    fn push(&mut self, x: f32) {
        self.pos = if self.pos == 0 { N - 1 } else { self.pos - 1 };
        self.samples[0][self.pos] = x;
        self.samples[1][self.pos] = x;
    }

    #[inline]
    fn at(&self, age: usize) -> f32 {
        let i = self.pos + age;
        self.samples[i / N][i % N]
    }
}

/// One channel's state. Use separate instances for each stage and channel.
#[derive(Clone, Copy, Debug, Default)]
pub struct HalfBand {
    up: History<33>,
    down: History<TAPS>,
}

impl HalfBand {
    /// Produce two high-rate samples for one input sample.
    #[inline]
    pub fn up(&mut self, kernel: &HalfBandKernel, x: f32) -> [f32; 2] {
        self.up.push(x);
        let odd = kernel
            .odd
            .iter()
            .enumerate()
            .map(|(i, h)| h * self.up.at(i))
            .sum::<f32>()
            * 2.0;
        [self.up.at(16), odd]
    }

    /// Decimate a pair, taking the output on the first high-rate sample.
    #[inline]
    pub fn down(&mut self, kernel: &HalfBandKernel, pair: [f32; 2]) -> f32 {
        self.down.push(pair[0]);
        let mut y = 0.5 * self.down.at(32);
        for (i, h) in kernel.odd.iter().enumerate() {
            y += h * self.down.at(2 * i + 1);
        }
        self.down.push(pair[1]);
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dc_and_impulse_have_unity_gain_and_known_delay() {
        let k = HalfBandKernel::default();
        let mut stage = HalfBand::default();
        let impulse: Vec<_> = (0..160)
            .map(|n| {
                let pair = stage.up(&k, if n == 0 { 1.0 } else { 0.0 });
                stage.down(&k, pair)
            })
            .collect();
        let peak = impulse
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.abs().total_cmp(&b.abs()))
            .unwrap()
            .0;
        assert_eq!(peak, LATENCY);
        assert!((impulse.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        let mut stage = HalfBand::default();
        let mut last = 0.0;
        for _ in 0..160 {
            let pair = stage.up(&k, 0.75);
            last = stage.down(&k, pair);
            assert!((pair[0] - 0.75).abs() < 1e-5 || last.abs() < 0.75);
        }
        assert!((last - 0.75).abs() < 1e-5);
    }

    #[test]
    fn interpolation_rejects_the_image() {
        let k = HalfBandKernel::default();
        let mut stage = HalfBand::default();
        let (mut wanted, mut image) = ((0.0f64, 0.0f64), (0.0f64, 0.0f64));
        for n in 0..4096 {
            let x = (2.0 * PI * 0.125 * n as f64).sin() as f32;
            let pair = stage.up(&k, x);
            if n >= 1024 {
                for (j, y) in pair.into_iter().enumerate() {
                    let t = (2 * n + j) as f64;
                    let a = 2.0 * PI * 0.0625 * t;
                    let b = 2.0 * PI * 0.4375 * t;
                    wanted.0 += f64::from(y) * a.cos();
                    wanted.1 += f64::from(y) * a.sin();
                    image.0 += f64::from(y) * b.cos();
                    image.1 += f64::from(y) * b.sin();
                }
            }
        }
        assert!(image.0.hypot(image.1) < wanted.0.hypot(wanted.1) * 1e-4);
    }
}
