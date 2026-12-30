// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Real-time LFO oscillator and waveform shaping over a prepared [`Curve`].

use super::{Curve, Walk, FROZEN, GLOBAL, ONE_SIDED};
use crate::num::{round, s, Expo};

/// An LFO: its walk, its corners and its phase on a 32-bit circle.
#[derive(Debug, Clone, Default)]
pub struct Lfo {
    pub walk: Walk,
    pub phase: u32,
    pub value: f32,
    pub shape: LfoShape,
    /// The phase the LFO last started with (a free-running LFO resets to it).
    pub started: u32,
}

/// The LFO's set-up from its four parameters.
#[derive(Debug, Clone, Copy, Default)]
pub struct LfoShape {
    pub e: Expo,
    pub end: u32,
    pub rise: u32,
    pub fall: u32,
    pub fall_slope: f32,
    pub rise_slope: f32,
    /// Phase per walk step, unfrozen.
    pub dphi: i64,
    pub frozen: bool,
    pub one_sided: bool,
    pub start: u32,
}

const TWO32: f64 = 4_294_967_296.0;

impl LfoShape {
    pub fn new(c: &Curve, step: f64) -> LfoShape {
        let [speed, tension, skew, pw, offset] = c.lfo;
        let st = s(f64::from(s(((f64::from(tension.unsigned_abs() as f32)
            * (1.0 / 128.0))
            * 21f64.ln())
        .exp()
            - 1.0))
            * 0.05);
        let a = s((f64::from(st) * 999_999_984_306_749_440f64.ln()).exp() - 1.0);
        let e = Expo::new(if tension < 0 { -a } else { a });
        let pwf = pw as f32 * (1.0 / 128.0);
        let sk = skew as f32 * (1.0 / 256.0);
        let end: u32 = if pwf <= 0.0 {
            u32::MAX
        } else {
            round(f64::from((1.0 - pwf) * TWO32 as f32 - 1.0)) as u32
        };
        let mut r = (f64::from(s((1.0 - f64::from(pwf)) / 2.0))
            - f64::from(sk) * (1.0 - f64::from(pwf.abs())))
            * TWO32;
        if r > f64::from(end) - 1.0 {
            r = f64::from(end) - 1.0;
        }
        if r < 1.0 {
            r = 1.0;
        }
        let rise = round(r) as u32;
        let fall = if pwf >= 0.0 {
            rise
        } else {
            (round(r + f64::from(s(f64::from(pwf) * TWO32)))).max(1) as u32
        };
        let fall_slope = s(2.0 / f64::from(fall));
        let rise_slope = s(2.0 / (f64::from(end) - f64::from(rise)));
        let x = f64::from(s((f64::from(speed as f32 * (1.0 / 65536.0))
            * 10001f64.ln())
        .exp()
            - 1.0));
        let dphi = round((x * 6_871_947.673_6 * step).min(805_306_368.0));
        let start = (u64::from(rise) + (u64::from(end - rise) / 2) + 1)
            .wrapping_add(offset as u32 as u64) as u32;
        LfoShape {
            e,
            end,
            rise,
            fall,
            fall_slope,
            rise_slope,
            dphi,
            frozen: c.flags & FROZEN != 0,
            one_sided: c.flags & ONE_SIDED != 0,
            start,
        }
    }

    pub fn wave(&self, phase: u32) -> f32 {
        let x = if phase > self.end {
            1.0
        } else if phase < self.fall {
            1.0 - phase as f32 * self.fall_slope
        } else if phase < self.rise {
            -1.0
        } else {
            (phase - self.rise) as f32 * self.rise_slope - 1.0
        };
        if self.e.c0 == 0.0 {
            x
        } else if self.one_sided {
            let u = (x + 1.0) * 0.5;
            s(self.e.eval(f64::from(u)) * 2.0 - 1.0)
        } else {
            let v = s(self.e.eval(f64::from(x.abs())));
            if x < 0.0 { -v } else { v }
        }
    }
}

impl Lfo {
    /// A voice's LFO at note-on: the walk reset, the phase at its start (or the global counter's value).
    pub fn new(c: &Curve, step: f64, phase: Option<u32>) -> Lfo {
        let shape = LfoShape::new(c, step);
        let walk = Walk::new(c, step, 0.5, true);
        let phase = phase.unwrap_or(shape.start);
        Lfo {
            walk,
            phase,
            value: 0.0,
            shape,
            started: phase,
        }
    }

    /// The reset: the walk reset, the phase at its start (a free-running LFO's: the phase it last started with), the
    /// value 0.
    pub fn reset(&mut self, c: &Curve) {
        self.walk.reset(c, 0.0);
        self.phase = if c.flags & GLOBAL != 0 {
            self.started
        } else {
            self.shape.start
        };
        self.value = 0.0;
    }

    /// Starts the LFO at `s` steps (spec "Start, reset and steps"): its walk as an envelope's, the phase at the start
    /// plus `s` steps of the unfrozen phase step, kept as the phase a free-running LFO resets to.
    pub fn start_at(&mut self, c: &Curve, s: f64) {
        self.reset(c);
        self.walk.start_at(c, s);
        self.phase = self
            .shape
            .start
            .wrapping_add(round(s * self.shape.dphi as f64) as u32);
        self.started = self.phase;
        let w = &self.walk;
        if s >= 0.0 && !(w.i == 0 && !w.finished() && w.p < 1.0) {
            self.value = self::s(f64::from(w.out) * f64::from(self.shape.wave(self.phase)));
        }
    }

    pub fn advance(&mut self, c: &Curve, dt: f64) {
        let w = &self.walk;
        let first = |w: &Walk| w.i == 0 && !w.finished() && w.p < 1.0;
        let dt2 = if first(w) {
            (dt + (w.p - 1.0) / w.r).max(0.0)
        } else {
            dt
        };
        self.walk.advance(c, dt);
        if !first(&self.walk) {
            let d = if self.shape.frozen {
                0
            } else {
                round(dt2 * self.shape.dphi as f64)
            };
            self.phase = self.phase.wrapping_add(d as u32);
            self.value = s(f64::from(self.walk.out) * f64::from(self.shape.wave(self.phase)));
        }
    }
}
