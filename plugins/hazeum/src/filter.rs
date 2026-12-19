// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Per-voice stereo topology-preserving state-variable filter.
//! Coefficients are prepared outside the sample loop and smoothed over 5 ms.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Bypass,
    LowPass,
    BandPass,
    HighPass,
    Notch,
}

impl Mode {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::LowPass,
            2 => Self::BandPass,
            3 => Self::HighPass,
            4 => Self::Notch,
            _ => Self::Bypass,
        }
    }

    fn weights(self) -> [f64; 5] {
        let index = match self {
            Self::Bypass => 0,
            Self::LowPass => 1,
            Self::BandPass => 2,
            Self::HighPass => 3,
            Self::Notch => 4,
        };
        std::array::from_fn(|i| f64::from(i == index))
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    integrator_1: f64,
    integrator_2: f64,
}

impl State {
    fn process(&mut self, x: f64, coefficients: [f64; 4], weights: [f64; 5]) -> f64 {
        let [a1, a2, a3, k] = coefficients;
        let v3 = x - self.integrator_2;
        let band = a1 * self.integrator_1 + a2 * v3;
        let low = self.integrator_2 + a2 * self.integrator_1 + a3 * v3;
        self.integrator_1 = 2.0 * band - self.integrator_1;
        self.integrator_2 = 2.0 * low - self.integrator_2;
        let high = x - k * band - low;
        let outputs = [x, low, band, high, low + high];
        outputs.iter().zip(weights).map(|(sample, weight)| sample * weight).sum()
    }
}

#[derive(Clone, Copy, Default)]
struct Shape {
    coefficients: [f64; 4],
    weights: [f64; 5],
}

impl Shape {
    fn new(mode: Mode, hz: f32, q: f32, rate: f64) -> Self {
        let rate = if rate.is_finite() && rate >= 8000.0 { rate } else { 48000.0 };
        let hz = if hz.is_finite() { f64::from(hz).clamp(10.0, rate * 0.45) } else { 1000.0 };
        let q = if q.is_finite() { f64::from(q).clamp(0.5, 20.0) } else { 0.707 };
        let g = (std::f64::consts::PI * hz / rate).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        Self { coefficients: [a1, a2, g * a2, k], weights: mode.weights() }
    }
}

/// Steady-state magnitude of the same bilinear filter used by the voice renderer.
pub fn magnitude(mode: Mode, cutoff: f32, q: f32, rate: f64, frequency: f64) -> f64 {
    let rate = if rate.is_finite() && rate >= 8000.0 { rate } else { 48000.0 };
    let cutoff = if cutoff.is_finite() { f64::from(cutoff).clamp(10.0, rate * 0.45) } else { 1000.0 };
    let q = if q.is_finite() { f64::from(q).clamp(0.5, 20.0) } else { 0.707 };
    if mode == Mode::Bypass {
        return 1.0;
    }
    let g = (std::f64::consts::PI * cutoff / rate).tan();
    let r = (std::f64::consts::PI * frequency.clamp(0.0, rate * 0.499) / rate).tan() / g;
    let real = 1.0 - r * r;
    let imaginary = r / q;
    let numerator = match mode {
        Mode::Bypass => return 1.0,
        Mode::LowPass => 1.0,
        Mode::BandPass => r,
        Mode::HighPass => r * r,
        Mode::Notch => real.abs(),
    };
    numerator / real.hypot(imaginary).max(1e-12)
}

/// Coefficients shared by all voices for a render segment.
#[derive(Clone, Copy)]
pub struct Prepared {
    shape: Shape,
    smoothing: f64,
}

impl Prepared {
    pub fn new(mode: Mode, hz: f32, q: f32, rate: f64) -> Self {
        let rate = if rate.is_finite() && rate >= 8000.0 { rate } else { 48000.0 };
        Self { shape: Shape::new(mode, hz, q, rate), smoothing: 1.0 - (-1.0 / (rate * 0.005)).exp() }
    }
}

/// Two independent channels share the same smoothed filter controls.
#[derive(Clone, Copy, Default)]
pub struct Filter {
    channels: [State; 2],
    current: Shape,
    target: Shape,
    smoothing: f64,
    initialized: bool,
}

impl Filter {
    /// Set a prepared target without clearing the filter memory.
    pub fn set(&mut self, prepared: Prepared) {
        self.target = prepared.shape;
        self.smoothing = prepared.smoothing;
        if !self.initialized || (self.current.weights[0] == 1.0 && self.target.weights[0] == 1.0) {
            self.current = self.target;
            self.initialized = true;
        }
    }

    #[inline]
    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        if self.current.weights[0] == 1.0 && self.target.weights[0] == 1.0 {
            return input;
        }
        fn smooth(current: &mut [f64], target: &[f64], k: f64) {
            for (v, &t) in current.iter_mut().zip(target) {
                *v = if (t - *v).abs() < 1e-7 { t } else { *v + (t - *v) * k };
            }
        }
        smooth(&mut self.current.coefficients, &self.target.coefficients, self.smoothing);
        smooth(&mut self.current.weights, &self.target.weights, self.smoothing);
        if self.current.weights[0] == 1.0 && self.current.weights[1..].iter().all(|v| *v == 0.0) {
            return input;
        }
        std::array::from_fn(|ch| {
            self.channels[ch].process(f64::from(input[ch]), self.current.coefficients, self.current.weights) as f32
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(mode: Mode, frequency: f64) -> f64 {
        let rate = 48000.0;
        let mut f = Filter::default();
        f.set(Prepared::new(mode, 1000.0, 0.707, rate));
        let mut power = 0.0;
        for i in 0..24000 {
            let x = (2.0 * std::f64::consts::PI * frequency * i as f64 / rate).sin() as f32;
            let [a, b] = f.process([x, x]);
            assert_eq!(a, b);
            if i >= 12000 {
                power += f64::from(a).powi(2);
            }
        }
        (power / 12000.0).sqrt()
    }

    #[test]
    fn modes_have_distinct_frequency_responses() {
        assert!(rms(Mode::LowPass, 100.0) > 0.65);
        assert!(rms(Mode::LowPass, 10000.0) < 0.02);
        assert!(rms(Mode::HighPass, 100.0) < 0.02);
        assert!(rms(Mode::HighPass, 10000.0) > 0.65);
        assert!(rms(Mode::Notch, 1000.0) < 0.001);
        assert!(rms(Mode::BandPass, 1000.0) > 0.45);
    }

    #[test]
    fn displayed_response_matches_the_rendered_filter() {
        for mode in [Mode::Bypass, Mode::LowPass, Mode::BandPass, Mode::HighPass, Mode::Notch] {
            for frequency in [100.0, 1000.0, 10000.0] {
                let measured = rms(mode, frequency);
                let expected = magnitude(mode, 1000.0, 0.707, 48000.0, frequency) / 2.0_f64.sqrt();
                assert!((measured - expected).abs() < 0.002, "{mode:?} {frequency}: {measured} {expected}");
            }
        }
    }

    #[test]
    fn bypass_and_automation_are_finite_and_stereo_is_independent() {
        let mut f = Filter::default();
        f.set(Prepared::new(Mode::Bypass, 1000.0, 0.707, 48000.0));
        assert_eq!(f.process([0.25, -0.5]), [0.25, -0.5]);
        f.set(Prepared::new(Mode::LowPass, f32::NAN, f32::INFINITY, 48000.0));
        for i in 0..10000 {
            if i % 71 == 0 {
                f.set(Prepared::new(Mode::from_index((i % 5) as i32), (i % 25000) as f32, 20.0, 48000.0));
            }
            let [left, right] = f.process([0.5, 0.0]);
            assert!(left.is_finite());
            assert_eq!(right, 0.0);
        }
    }
}
