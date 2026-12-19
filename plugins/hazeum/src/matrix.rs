// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Per-voice LFOs and modulation routing. Values are evaluated at a short
//! control interval and smoothed before they reach the oscillator.

use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wave {
    #[default]
    Sine,
    Triangle,
    Ramp,
    Square,
}

impl Wave {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Triangle,
            2 => Self::Ramp,
            3 => Self::Square,
            _ => Self::Sine,
        }
    }

    pub fn sample(self, phase: f64) -> f32 {
        (match self {
            Self::Sine => (TAU * phase).sin(),
            Self::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            Self::Ramp => 2.0 * phase - 1.0,
            Self::Square => {
                if phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
        }) as f32
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Lfo {
    pub wave: Wave,
    pub rate: f32,
}

impl Default for Lfo {
    fn default() -> Self {
        Self { wave: Wave::Sine, rate: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Off,
    Lfo1,
    Lfo2,
    Velocity,
    Key,
}

impl Source {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Lfo1,
            2 => Self::Lfo2,
            3 => Self::Velocity,
            4 => Self::Key,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Off,
    Position,
    Pitch,
    Level,
    Pan,
    Cutoff,
    ModDepth,
    Warp,
}

impl Target {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Position,
            2 => Self::Pitch,
            3 => Self::Level,
            4 => Self::Pan,
            5 => Self::Cutoff,
            6 => Self::ModDepth,
            7 => Self::Warp,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Route {
    pub source: Source,
    pub target: Target,
    /// Bipolar depth in normalized destination units.
    pub amount: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Settings {
    pub lfos: [Lfo; 2],
    pub routes: [Route; 4],
}

impl Settings {
    pub fn active(self) -> bool {
        self.routes
            .iter()
            .any(|r| r.source != Source::Off && r.target != Target::Off && r.amount.is_finite() && r.amount != 0.0)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Values {
    pub position: f32,
    pub pitch: f32,
    pub level: f32,
    pub pan: f32,
    pub cutoff: f32,
    pub depth: f32,
    pub warp: f32,
}

impl Values {
    fn add(&mut self, target: Target, value: f32) {
        match target {
            Target::Off => {}
            Target::Position => self.position += value,
            Target::Pitch => self.pitch += value,
            Target::Level => self.level += value,
            Target::Pan => self.pan += value,
            Target::Cutoff => self.cutoff += value,
            Target::ModDepth => self.depth += value,
            Target::Warp => self.warp += value,
        }
    }

    fn smooth_to(&mut self, target: Self, k: f32) {
        fn move_value(v: &mut f32, t: f32, k: f32) {
            let t = t.clamp(-1.0, 1.0);
            *v = if (t - *v).abs() < 1e-6 { t } else { *v + (t - *v) * k };
        }
        move_value(&mut self.position, target.position, k);
        move_value(&mut self.pitch, target.pitch, k);
        move_value(&mut self.level, target.level, k);
        move_value(&mut self.pan, target.pan, k);
        move_value(&mut self.cutoff, target.cutoff, k);
        move_value(&mut self.depth, target.depth, k);
        move_value(&mut self.warp, target.warp, k);
    }

    fn active(self) -> bool {
        [self.position, self.pitch, self.level, self.pan, self.cutoff, self.depth, self.warp].iter().any(|v| *v != 0.0)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Step {
    pub before: Values,
    pub after: Values,
}

#[derive(Clone, Copy, Default)]
pub struct Matrix {
    phases: [f64; 2],
    current: Values,
}

impl Matrix {
    pub fn active(&self, settings: Settings) -> bool {
        settings.active() || self.current.active()
    }

    /// Advance the LFOs even when no routes are active so live routing starts
    /// at the current phase. A 4 ms smoother suppresses discontinuous shapes.
    pub fn advance(&mut self, s: Settings, velocity: f32, key: u8, rate: f64, frames: usize) -> Step {
        let mut lfo = [0.0; 2];
        let active = self.active(s);
        for (i, settings) in s.lfos.iter().enumerate() {
            let hz = if settings.rate.is_finite() { f64::from(settings.rate).clamp(0.02, 40.0) } else { 1.0 };
            let delta = hz * frames as f64 / rate.max(8000.0);
            let middle = (self.phases[i] + delta * 0.5).rem_euclid(1.0);
            if active {
                lfo[i] = settings.wave.sample(middle);
            }
            self.phases[i] = (self.phases[i] + delta).rem_euclid(1.0);
        }
        if !active {
            return Step::default();
        }
        let mut target = Values::default();
        for route in s.routes {
            let source = match route.source {
                Source::Off => 0.0,
                Source::Lfo1 => lfo[0],
                Source::Lfo2 => lfo[1],
                Source::Velocity => velocity.clamp(0.0, 1.0),
                Source::Key => ((f32::from(key) - 60.0) / 60.0).clamp(-1.0, 1.0),
            };
            if route.amount.is_finite() {
                target.add(route.target, source * route.amount.clamp(-1.0, 1.0));
            }
        }
        let before = self.current;
        let k = (1.0 - (-(frames as f64) / (rate.max(8000.0) * 0.004)).exp()) as f32;
        self.current.smooth_to(target, k);
        Step { before, after: self.current }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_route_bipolar_amounts_and_smooth_changes() {
        let mut m = Matrix::default();
        let mut s = Settings::default();
        s.routes[0] = Route { source: Source::Velocity, target: Target::Pitch, amount: -0.5 };
        let first = m.advance(s, 1.0, 60, 48000.0, 16);
        assert!(first.after.pitch < 0.0 && first.after.pitch > -0.5);
        for _ in 0..1000 {
            m.advance(s, 1.0, 60, 48000.0, 16);
        }
        assert_eq!(m.current.pitch, -0.5);
        s.routes[0] = Route::default();
        assert!(m.active(s));
        for _ in 0..1000 {
            m.advance(s, 1.0, 60, 48000.0, 16);
        }
        assert!(!m.active(s));
    }

    #[test]
    fn lfos_keep_phase_across_blocks_and_are_independent() {
        let mut a = Matrix::default();
        let mut b = Matrix::default();
        let s = Settings {
            lfos: [Lfo { wave: Wave::Triangle, rate: 2.0 }, Lfo { wave: Wave::Square, rate: 3.0 }],
            ..Settings::default()
        };
        a.advance(s, 0.0, 60, 48000.0, 1234);
        for n in [200, 300, 734] {
            b.advance(s, 0.0, 60, 48000.0, n);
        }
        for (x, y) in a.phases.iter().zip(b.phases) {
            assert!((x - y).abs() < 1e-12);
        }
        assert_ne!(a.phases[0], a.phases[1]);
    }
}
