// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Mapping curve walker and lookup-table evaluators over a prepared [`Curve`].

use super::Curve;
use crate::num::s;

/// A map walked from its start in steps of `dx` (spec "Walking a map"); the values after each step.
pub struct MapWalk<'a> {
    c: &'a Curve,
    i: usize,
    p: f64,
    r: f64,
    from: f32,
    by: f32,
    centre: f64,
    pub out: f32,
}

impl<'a> MapWalk<'a> {
    pub fn new(c: &'a Curve, centre: f64) -> MapWalk<'a> {
        let d = f64::from(c.points[0].dist);
        let (p, r) = if d == 0.0 { (1.0, 1.0) } else { (0.0, 1.0 / d) };
        let from = s(c.level(0, 0.0, centre, true));
        MapWalk {
            c,
            i: 0,
            p,
            r,
            from,
            by: 0.0,
            centre,
            out: from,
        }
    }

    pub fn advance(&mut self, dt: f64) -> f32 {
        let c = self.c;
        self.p += dt * self.r;
        while self.p >= 1.0 {
            self.p = if self.r == 0.0 {
                dt
            } else {
                (self.p - 1.0) / self.r
            };
            self.from = s(c.level(self.i, 0.0, self.centre, true));
            let moved = self.i + 1 < c.points.len();
            if moved {
                self.i += 1;
            }
            self.by = s(c.level(self.i, 0.0, self.centre, true) - f64::from(self.from));
            if !moved {
                (self.p, self.r) = (0.0, 0.0);
                break;
            }
            let d = f64::from(c.points[self.i].dist);
            if d > 0.0 {
                self.r = 1.0 / d;
                self.p *= self.r;
            } else {
                self.r = 1.0;
                self.p += 1.0;
            }
        }
        self.out = s(f64::from(self.from) + f64::from(c.progress(self.i, self.p) * self.by));
        self.out
    }
}

/// A map as a table (spec "A map as a table of 1025 entries"): entry 0 the value at the start, then one step of `dx`
/// per entry, `n + 1` entries.
pub fn map_table(c: &Curve, centre: f64, dx: f64, n: usize) -> Vec<f32> {
    let mut w = MapWalk::new(c, centre);
    let mut t = Vec::with_capacity(n + 1);
    t.push(w.out);
    for _ in 0..n {
        t.push(w.advance(dx));
    }
    t
}

/// A map's value at `x` (key, velocity, unison and random maps, read at note-on; spec plugins/sytrus.md "Maps").
pub fn map_at(c: &Curve, x: f64, centre: f64) -> f32 {
    if c.is_flat() {
        return s(c.level(0, 0.0, centre, true));
    }
    if c.points.len() == 2
        && matches!(c.points[1].mode, 0 | 1 | 7 | 8 | 9 | 11 | 12)
        && c.points[1].tension.to_bits() == 0
    {
        let t0 = s(c.level(0, 0.0, centre, true));
        let t1 = s(c.level(1, 0.0, centre, true));
        let x = x.clamp(0.0, 1.0);
        return s(f64::from(t0) * (1.0 - x) + f64::from(t1) * x);
    }
    let mut w = MapWalk::new(c, centre);
    w.advance(x)
}
