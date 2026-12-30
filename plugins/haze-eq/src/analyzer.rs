// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The spectrum behind the curves (Haze design; the original's look was not captured): an FFT of the monitored
//! signal mapped to the graph's columns, tilted by the pivot slope and smoothed over time.
//!
// spec: plugins/lemon-parametric-eq-2.md §2 "Spectrum"

use ui::visualization::{log_frequency, Spectrum};

/// FFT sizes by "Frequency precision" (Low .. Highest).
pub const SIZES: [usize; 4] = [2048, 4096, 8192, 16384];
/// Pivot slopes in dB/oct by index.
pub const SLOPES: [f32; 5] = [0.0, 1.5, 3.0, 4.5, 6.0];
/// How much of the old value stays per frame when the level falls.
const FALL: [f32; 5] = [0.0, 0.45, 0.7, 0.85, 0.93];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub precision: usize,
    pub slope: usize,
    pub smoothing: usize,
    pub average: bool,
}

#[derive(Default)]
pub struct Analyzer {
    spectrum: Option<Spectrum>,
    /// Smoothed level per column in dB.
    pub cols: Vec<f32>,
}

impl Analyzer {
    pub fn size_for(look: &Look) -> usize {
        SIZES[look.precision.min(3)]
    }

    /// Analyze a power-of-two snapshot on the UI thread.
    pub fn update(&mut self, samples: &[f32], rate: f32, cols: usize, look: &Look) {
        let n = samples.len();
        if n < 2 || !n.is_power_of_two() || !rate.is_finite() || rate <= 0.0 {
            return;
        }
        if self.spectrum.as_ref().is_none_or(|s| s.size() != n) {
            self.spectrum = Some(Spectrum::new(n));
        }
        let spectrum = self.spectrum.as_mut().unwrap();
        spectrum.analyze(samples);
        let slope = SLOPES[look.slope.min(4)];
        let fall = FALL[look.smoothing.min(4)];
        if self.cols.len() != cols {
            self.cols = vec![-150.0; cols];
        }
        for (x, c) in self.cols.iter_mut().enumerate() {
            let f0 = log_frequency(x as f32 / cols as f32, 20.0, 20000.0);
            let f1 = log_frequency((x + 1) as f32 / cols as f32, 20.0, 20000.0);
            let m = spectrum.band(f0, f1, rate);
            let fc = (f0 * f1).sqrt();
            let db = 20.0 * m.max(1e-9).log10() + slope * (fc / 1000.0).log2();
            *c = if look.average {
                *c + (db - *c) * (1.0 - fall).max(0.15)
            } else if db >= *c {
                db
            } else {
                db + (*c - db) * fall
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::effects::eq::freq_hz;
    use std::f32::consts::PI;

    #[test]
    fn a_sine_shows_at_its_frequency() {
        let rate = 44100.0;
        let n = 4096;
        let s: Vec<f32> = (0..n)
            .map(|i| (2.0 * PI * 1000.0 * i as f32 / rate).sin())
            .collect();
        let mut a = Analyzer::default();
        let look = Look {
            precision: 1,
            slope: 0,
            smoothing: 0,
            average: false,
        };
        a.update(&s, rate, 500, &look);
        let peak = (0..500)
            .max_by(|&x, &y| a.cols[x].total_cmp(&a.cols[y]))
            .unwrap();
        let hz = freq_hz(peak as f64 / 500.0);
        assert!((hz - 1000.0).abs() < 40.0, "{hz}");
        assert!(
            a.cols[peak] > -3.0 && a.cols[peak] < 1.0,
            "{}",
            a.cols[peak]
        );
    }
}
