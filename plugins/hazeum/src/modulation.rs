// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! A sine modulator and periodic phase warps for each oscillator voice.

use std::f64::consts::TAU;

/// Labels shared by host parameters, HZUM registry, and editor controls.
pub const WARP_NAMES: &[&str] = &["Off", "Bend", "Asymmetric", "Fold", "Sync", "Shape"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Off,
    Frequency,
    Phase,
    Ring,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Warp {
    #[default]
    Off,
    Bend,
    Asymmetric,
    Fold,
    Sync,
    Shape,
}

impl Mode {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Frequency,
            2 => Self::Phase,
            3 => Self::Ring,
            _ => Self::Off,
        }
    }
    fn weights(self) -> [f64; 3] {
        [
            self == Self::Frequency,
            self == Self::Phase,
            self == Self::Ring,
        ]
        .map(f64::from)
    }
}

impl Warp {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Bend,
            2 => Self::Asymmetric,
            3 => Self::Fold,
            4 => Self::Sync,
            5 => Self::Shape,
            _ => Self::Off,
        }
    }
    fn weights(self) -> [f64; 5] {
        [
            self == Self::Bend,
            self == Self::Asymmetric,
            self == Self::Fold,
            self == Self::Sync,
            self == Self::Shape,
        ]
        .map(f64::from)
    }
}

/// Controls for an additional serial phase warp after the main modulator.
#[derive(Clone, Copy, Debug, Default)]
pub struct WarpSettings {
    pub mode: Warp,
    pub amount: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub mode: Mode,
    pub ratio: f32,
    pub depth: f32,
    pub warp: Warp,
    pub amount: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Off,
            ratio: 1.0,
            depth: 0.0,
            warp: Warp::Off,
            amount: 0.0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Shape {
    mode: [f64; 3],
    warp: [f64; 5],
    ratio: f64,
    depth: f64,
    amount: f64,
}

/// One sample's controls, shared by all unison oscillators of a voice.
#[derive(Clone, Copy, Default)]
pub struct Frame {
    pub frequency: f64,
    pub offset: f64,
    pub ring: f64,
    warp: [f64; 5],
    amount: f64,
}

impl Frame {
    /// Continuous periodic phase maps. The input and output are measured in cycles.
    #[inline]
    pub fn phase(self, phase: f64) -> f64 {
        if self.offset == 0.0 && (self.amount == 0.0 || self.warp == [0.0; 5]) {
            return phase;
        }
        let p = (phase + self.offset).rem_euclid(1.0);
        if self.amount == 0.0 || self.warp == [0.0; 5] {
            return p;
        }
        let bend = if self.warp[0] != 0.0 {
            (TAU * p).sin() / TAU
        } else {
            0.0
        };
        let asym = if p < 0.5 { p } else { 1.0 - p };
        // A periodic phase displacement can fold locally without introducing a
        // discontinuity at the cycle boundary at intermediate amounts.
        let fold = if self.warp[2] != 0.0 {
            0.2 * (2.0 * TAU * p).sin()
        } else {
            0.0
        };
        // Windowed hard-sync multiplier: smooth integer-bounded ratio shift.
        let sync_ratio = 1.0 + 3.0 * self.amount * self.warp[3];
        let base = if self.warp[3] != 0.0 {
            (p * sync_ratio).rem_euclid(1.0)
        } else {
            p
        };
        // Cubic waveshaping phase distortion, periodic and zero at cycle boundaries.
        let shape = if self.warp[4] != 0.0 {
            0.14 * (3.0 * TAU * p).sin()
        } else {
            0.0
        };
        (base
            + self.amount
                * (self.warp[0] * bend
                    + self.warp[1] * 0.9 * asym
                    + self.warp[2] * fold
                    + self.warp[4] * shape))
            .rem_euclid(1.0)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Modulator {
    phase: f64,
    current: Shape,
    target: Shape,
    smoothing: f64,
    initialized: bool,
}

impl Modulator {
    pub fn set(&mut self, s: Settings, rate: f64) {
        let bounded = |v: f32, lo, hi, fallback| {
            if v.is_finite() {
                f64::from(v).clamp(lo, hi)
            } else {
                fallback
            }
        };
        self.target = Shape {
            mode: s.mode.weights(),
            warp: s.warp.weights(),
            ratio: bounded(s.ratio, 0.125, 8.0, 1.0),
            depth: bounded(s.depth, 0.0, 1.0, 0.0),
            amount: bounded(s.amount, 0.0, 1.0, 0.0),
        };
        self.smoothing = 1.0 - (-1.0 / (rate.max(8000.0) * 0.005)).exp();
        if !self.initialized {
            self.current = self.target;
            self.initialized = true;
        }
    }

    /// Conservative upper bound on phase speed for selecting the band-limited table.
    pub fn bandwidth(&self) -> f64 {
        let s = self.current;
        let t = self.target;
        let depth = s.depth.max(t.depth);
        let ratio = s.ratio.max(t.ratio);
        let fm = s.mode[0].max(t.mode[0]);
        let pm = s.mode[1].max(t.mode[1]);
        let ring = s.mode[2].max(t.mode[2]);
        let warp = s.warp[0].max(t.warp[0])
            + 0.9 * s.warp[1].max(t.warp[1])
            + 0.4 * TAU * s.warp[2].max(t.warp[2])
            + 3.0 * s.warp[3].max(t.warp[3])
            + 0.42 * TAU * s.warp[4].max(t.warp[4]);
        (1.0 + depth * (1.5 * fm + std::f64::consts::PI * ratio * pm + ratio * ring))
            * (1.0 + s.amount.max(t.amount) * warp)
    }

    #[inline]
    pub fn next(&mut self, base: f64, rate: f64) -> Frame {
        if self.current.mode == [0.0; 3]
            && self.target.mode == [0.0; 3]
            && self.current.warp == [0.0; 5]
            && self.target.warp == [0.0; 5]
        {
            return Frame {
                frequency: 1.0,
                ring: 1.0,
                ..Frame::default()
            };
        }
        let k = self.smoothing;
        let glide = |v: &mut f64, target: f64| {
            *v = if (target - *v).abs() < 1e-7 {
                target
            } else {
                *v + (target - *v) * k
            };
        };
        for i in 0..3 {
            glide(&mut self.current.mode[i], self.target.mode[i]);
        }
        for i in 0..5 {
            glide(&mut self.current.warp[i], self.target.warp[i]);
        }
        glide(&mut self.current.ratio, self.target.ratio);
        glide(&mut self.current.depth, self.target.depth);
        glide(&mut self.current.amount, self.target.amount);
        let s = self.current;
        let modulator = if s.mode[0] + s.mode[1] + s.mode[2] > 0.0 {
            (TAU * self.phase).sin()
        } else {
            0.0
        };
        self.phase = (self.phase + base * s.ratio / rate).rem_euclid(1.0);
        Frame {
            frequency: 1.0 + 1.5 * s.mode[0] * s.depth * modulator,
            offset: 0.5 * s.mode[1] * s.depth * modulator,
            ring: 1.0 + s.mode[2] * s.depth * (modulator - 1.0),
            warp: s.warp,
            amount: s.amount,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_warps_wrap_and_remain_finite() {
        for warp in [
            Warp::Bend,
            Warp::Asymmetric,
            Warp::Fold,
            Warp::Sync,
            Warp::Shape,
        ] {
            let mut m = Modulator::default();
            m.set(
                Settings {
                    warp,
                    amount: 1.0,
                    ratio: 1.0,
                    ..Settings::default()
                },
                48000.0,
            );
            let f = m.next(440.0, 48000.0);
            for i in 0..1000 {
                let p = i as f64 / 1000.0;
                let a = f.phase(p);
                assert!((0.0..1.0).contains(&a));
                assert!((a - f.phase(p + 1.0)).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn warp_is_continuous_at_cycle_boundary_and_respects_bandwidth() {
        let distance = |a: f64, b: f64| (b - a + 0.5).rem_euclid(1.0) - 0.5;
        let eps = 1e-6;
        for warp in [Warp::Bend, Warp::Asymmetric, Warp::Fold, Warp::Shape] {
            for amount in [0.25, 0.5, 0.75, 1.0] {
                let mut m = Modulator::default();
                m.set(
                    Settings {
                        warp,
                        amount,
                        ..Settings::default()
                    },
                    48000.0,
                );
                let bound = m.bandwidth();
                let f = m.next(440.0, 48000.0);
                assert!(distance(f.phase(1.0 - eps), f.phase(0.0)).abs() <= bound * eps + 1e-10);
                for i in 0..1000 {
                    let p = i as f64 / 1000.0;
                    let speed = distance(f.phase(p), f.phase(p + eps)).abs() / eps;
                    assert!(
                        speed <= bound + 1e-5,
                        "{warp:?} {amount}: {speed} > {bound}"
                    );
                }
            }
        }
        let mut m = Modulator::default();
        m.set(
            Settings {
                warp: Warp::Fold,
                amount: 1.0,
                ..Settings::default()
            },
            48000.0,
        );
        let f = m.next(440.0, 48000.0);
        assert!(distance(f.phase(0.25), f.phase(0.25 + eps)) < 0.0);
    }

    #[test]
    fn modes_modulate_frequency_phase_and_amplitude_separately() {
        for mode in [Mode::Frequency, Mode::Phase, Mode::Ring] {
            let mut m = Modulator::default();
            m.set(
                Settings {
                    mode,
                    ratio: 2.0,
                    depth: 0.8,
                    ..Settings::default()
                },
                48000.0,
            );
            let mut changed = [false; 3];
            for _ in 0..1000 {
                let f = m.next(440.0, 48000.0);
                changed[0] |= (f.frequency - 1.0).abs() > 0.1;
                changed[1] |= f.offset.abs() > 0.1;
                changed[2] |= (f.ring - 1.0).abs() > 0.1;
            }
            assert_eq!(
                changed,
                [
                    mode == Mode::Frequency,
                    mode == Mode::Phase,
                    mode == Mode::Ring
                ]
            );
        }
    }

    #[test]
    fn mode_automation_is_smoothed() {
        let mut m = Modulator::default();
        m.set(
            Settings {
                ratio: 1.0,
                ..Settings::default()
            },
            48000.0,
        );
        m.next(440.0, 48000.0);
        m.set(
            Settings {
                mode: Mode::Ring,
                ratio: 1.0,
                depth: 1.0,
                ..Settings::default()
            },
            48000.0,
        );
        let first = m.next(440.0, 48000.0);
        assert!((first.ring - 1.0).abs() < 0.01);
        let mut last = first;
        for _ in 0..10000 {
            last = m.next(440.0, 48000.0);
        }
        assert!((last.ring - 1.0).abs() > 0.1);
    }
}
