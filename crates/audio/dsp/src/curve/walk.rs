// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Real-time envelope walk state machine over a prepared [`Curve`].

use super::{Curve, ENVELOPE};
use crate::num::s;

/// Stages of a walk.
pub const ATTACK: u8 = 1;
pub const DECAY: u8 = 3;
pub const WAITING: u8 = 5;
pub const RELEASED: u8 = 6;
pub const FINISHED: u8 = 9;

/// A walk along an envelope (or an LFO's own curve), with Sytrus's per-voice scales, offset, step points and
/// note-off.
#[derive(Debug, Clone, Default)]
pub struct Walk {
    pub i: usize,
    pub p: f64,
    pub r: f64,
    pub from: f32,
    pub by: f32,
    pub o: f32,
    pub stage: u8,
    pub out: f32,
    /// The loop stops at the hold point.
    pub stop_at_hold: bool,
    /// The decay point has been passed once.
    pub passed_decay: bool,
    /// Time scales: attack, decay, sustain offset, release.
    pub scales: [f32; 4],
    /// The walk's step in the curve's unit.
    pub step: f64,
    pub centre: f64,
    /// Levels are kept within 0..1.
    pub limit: bool,
    // Step points.
    pub step_pos: i32,
    pub holding: bool,
    pub held: f32,
    pub passed_step: bool,
    pub rank: i32,
    pub count: i32,
}

impl Walk {
    pub fn new(c: &Curve, step: f64, centre: f64, limit: bool) -> Walk {
        let scales = if c.kind == ENVELOPE {
            c.scales.map(|v| v as f32 / 128.0)
        } else {
            [1.0, 1.0, 0.0, 1.0]
        };
        let mut w = Walk {
            step,
            centre,
            limit,
            scales,
            step_pos: -1,
            ..Walk::default()
        };
        w.reset(c, 0.0);
        w
    }

    /// A walk with the scales attack 1, decay 1, sustain offset 0, release 1 whatever the curve stores (Love Philter's
    /// patterns).
    pub fn unscaled(c: &Curve, step: f64, centre: f64) -> Walk {
        let mut w = Walk {
            step,
            centre,
            limit: true,
            scales: [1.0, 1.0, 0.0, 1.0],
            step_pos: -1,
            ..Walk::default()
        };
        w.reset(c, 0.0);
        w
    }

    pub fn finished(&self) -> bool {
        self.stage >= FINISHED
    }

    /// Starts the walk at `s` steps from the curve's beginning (spec "Starting at a time"): reset, the time folded into
    /// the loop and walked in one step; a negative `s` makes the first segment end `-s` steps from now.
    pub fn start_at(&mut self, c: &Curve, s: f64) {
        self.reset(c, 0.0);
        if s < 0.0 {
            if !self.finished() {
                (self.r, self.p) = (-1.0 / s, 0.0);
            }
            return;
        }
        let t = s * self.step;
        let t = match (c.loop_start, c.hold) {
            (l, h) if l >= 0 && h >= 0 => {
                let a = c.time_to(l as usize);
                let len = c.time_to(h as usize) - a;
                if len > 0.0 {
                    let u = t - a;
                    let k = f64::from(self::s(u / len)).trunc();
                    (a + u) - k * len
                } else {
                    t
                }
            }
            _ => t,
        };
        if self.step != 0.0 {
            self.advance(c, t / self.step);
        }
    }

    fn lvl(&self, c: &Curve, i: usize) -> f64 {
        c.level(i, self.o, self.centre, self.limit)
    }

    /// The reset, with an offset the owner gives (portamento, a global envelope).
    pub fn reset(&mut self, c: &Curve, offset: f32) {
        self.passed_decay = false;
        self.holding = false;
        self.passed_step = false;
        self.step_pos = -1;
        if !c.enabled {
            (self.stage, self.from, self.by, self.out, self.p, self.r) =
                (FINISHED, 0.0, 0.0, 0.0, 0.0, 0.0);
            return;
        }
        self.i = 0;
        self.o = offset;
        self.stage = if c.decay >= 0 { ATTACK } else { DECAY };
        let d = f64::from(c.points[0].dist);
        if d == 0.0 {
            (self.p, self.r) = (1.0, 1.0);
        } else {
            (self.p, self.r) = (0.0, self.step / d);
        }
        self.from = s(self.lvl(c, 0));
        self.by = 0.0;
        self.out = self.from;
        self.stop_at_hold = c.loop_empty;
        if c.kind == ENVELOPE {
            self.rescale(c);
        }
    }

    /// An envelope's offset and output from its scales, as at its reset.
    pub fn rescale(&mut self, c: &Curve) {
        if !c.enabled || self.i != 0 {
            return;
        }
        if self.stage > ATTACK {
            self.o = if c.sustain >= 0 { self.scales[2] } else { 0.0 };
        }
        self.out = s(self.lvl(c, 0));
        self.stop_at_hold = c.loop_empty || self.scales[1] <= 0.0;
    }

    /// One step of `dt` control blocks.
    pub fn advance(&mut self, c: &Curve, dt: f64) {
        if self.stage >= FINISHED {
            return;
        }
        self.p += dt * self.r;
        let last = c.points.len() - 1;
        while self.p >= 1.0 {
            self.p = if self.r == 0.0 {
                dt
            } else {
                (self.p - 1.0) / self.r
            };
            self.from = s(self.lvl(c, self.i));
            if c.has_steps && c.points[self.i].step != 0 && self.stage < RELEASED {
                self.passed_step = true;
                if self.stage == WAITING {
                    self.release_now(c);
                    self.from = s(self.lvl(c, self.i));
                } else if self.count > 0 {
                    let pos =
                        self.step_pos.max(0) - 2 + i32::from(c.points[self.i].step) + self.count;
                    self.step_pos = pos.rem_euclid(self.count);
                    self.holding = self.step_pos != self.rank;
                    if self.holding {
                        self.held = self.from;
                    }
                }
            }
            let i = self.i as i32;
            let mut stopped = false;
            if c.hold < 0 || i < c.hold || self.stage >= RELEASED {
                if c.decay >= 0 && i == c.decay && !self.passed_decay {
                    self.stage = self.stage.max(DECAY);
                    self.o = self.scales[2];
                    self.passed_decay = true;
                }
                if self.i == last {
                    self.stage = FINISHED;
                    (self.by, self.p, self.r) = (0.0, 0.0, 0.0);
                    self.out = self.from;
                    return;
                }
                self.i += 1;
            } else if c.loop_start < 0 || self.stop_at_hold {
                stopped = true;
            } else {
                self.i = c.loop_start as usize + 1;
                self.passed_decay = true;
            }
            if self.holding {
                self.from = self.held;
                self.by = 0.0;
            } else {
                self.by = s(self.lvl(c, self.i) - f64::from(self.from));
            }
            if stopped {
                (self.p, self.r) = (0.0, 0.0);
                break;
            }
            let scale = match self.stage {
                0..=2 => self.scales[0],
                3..=5 => self.scales[1],
                _ => {
                    if c.sustain >= 0 {
                        self.scales[3]
                    } else {
                        self.scales[1]
                    }
                }
            };
            let length = f64::from(c.points[self.i].dist) * f64::from(scale);
            if length <= 0.0 {
                self.r = 1.0;
                self.p += 1.0;
            } else {
                self.r = self.step / length;
                self.p *= self.r;
            }
        }
        self.out = if self.by == 0.0 {
            self.from
        } else {
            s(f64::from(self.from) + f64::from(c.progress(self.i, self.p) * self.by))
        };
    }

    /// Note-off (Sytrus).
    pub fn release(&mut self, c: &Curve) {
        if self.stage >= RELEASED || !c.enabled {
            return;
        }
        if c.has_steps
            && self.passed_step
            && !self.holding
            && self.count >= 2
            && self.stage != WAITING
            && self.find_step(c)
        {
            self.stage = WAITING;
            return;
        }
        self.release_now(c);
    }

    /// Note-off without the wait for a step.
    fn release_now(&mut self, c: &Curve) {
        if c.sustain >= 0 {
            let sp = c.sustain as usize;
            self.i = sp;
            let lv = c.level(sp, self.o, self.centre, false);
            self.o = s(f64::from(self.o) + (f64::from(self.out) - lv));
            self.p = 1.0;
            self.holding = false;
        }
        self.stage = RELEASED;
        if self.r == 0.0 {
            self.p = 1.0;
        }
    }

    /// The count of keys dropped below 1: a walk waiting for a step is released.
    pub fn keys_gone(&mut self, c: &Curve) {
        if self.stage == WAITING && self.count < 1 {
            self.release_now(c);
        }
    }

    /// Whether a step point lies ahead of the walk (from the sustain point on, round the loop).
    fn find_step(&self, c: &Curve) -> bool {
        let n = c.points.len();
        let mut k = self.i;
        for _ in 0..=n {
            if c.points[k].step != 0 {
                return true;
            }
            k += 1;
            if c.loop_start >= 0 && c.sustain >= 0 && k as i32 > c.sustain {
                k = c.loop_start as usize + 1;
            }
            if k >= n {
                return false;
            }
        }
        false
    }

    /// Velocity skip (switch 9 bit 1): one step of `dt` so that the walk skips into its attack.
    pub fn time_to_decay(&self, c: &Curve) -> f64 {
        if c.decay < 0 {
            0.0
        } else {
            c.time_to(c.decay as usize)
        }
    }
}
