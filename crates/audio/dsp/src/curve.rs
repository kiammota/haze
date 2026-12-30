// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Image-Line's curves as Citrus and Pulp Filter use them: envelopes, LFOs and maps, a list of points joined by shaped segments,
//! with a decay point, a loop and a sustain point. The stream, the preparation, the thirteen segment modes, the
//! walks (with Sytrus's note-off, step points and global envelopes, and Love Philter's starts at a time) and the LFO
//! oscillator.
//
// spec: plugins/image-line-curves.md

use crate::num::{round, s, Expo, Reader};

mod lfo;
mod map;
mod walk;

pub use lfo::{Lfo, LfoShape};
pub use map::{map_at, map_table, MapWalk};
pub use walk::{Walk, ATTACK, DECAY, FINISHED, RELEASED, WAITING};

pub const ENVELOPE: i32 = 1;
pub const LFO: i32 = 2;
pub const MAP: i32 = 3;

/// Flag 0x01: tempo-synced. 0x02: free-running (an LFO), global (an envelope). 0x04: one-sided LFO tension.
/// 0x08: frozen LFO.
pub const SYNCED: u8 = 0x01;
pub const GLOBAL: u8 = 0x02;
pub const ONE_SIDED: u8 = 0x04;
pub const FROZEN: u8 = 0x08;

const W16: f64 = 1.525_878_906_25e-5;
const TINY24: f64 = 5.960_464_477_539_063e-8;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub dist: f32,
    pub level: f32,
    pub tension: f32,
    pub mode: u8,
    pub step: u8,
}

/// A curve as loaded, with what its preparation works out.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    pub kind: i32,
    pub points: Vec<Point>,
    pub flags: u8,
    pub enabled: bool,
    pub decay: i32,
    pub loop_start: i32,
    pub sustain: i32,
    /// Envelope time scales as stored (1/128): attack, decay, sustain offset, release.
    pub scales: [i32; 4],
    /// LFO: speed, tension, skew, pulse width, phase offset.
    pub lfo: [i32; 5],
    // Preparation.
    pub hold: i32,
    pub loop_empty: bool,
    /// Per point: the segment coefficients and whether the segment is a straight line.
    pub coef: Vec<([f32; 3], bool)>,
    pub weights: Vec<f32>,
    /// The curve counts its step points.
    pub has_steps: bool,
}

impl Curve {
    /// A curve's defaults when the stream does not hold one of the expected kind: one point at level 0 (an LFO:
    /// 0.5), no markers, disabled, an envelope's scales 128, 128, 0, 128.
    pub fn default_of(kind: i32) -> Curve {
        let level = if kind == LFO { 0.5 } else { 0.0 };
        let mut c = Curve {
            kind,
            points: vec![Point {
                level,
                ..Point::default()
            }],
            flags: 0,
            enabled: false,
            decay: -1,
            loop_start: -1,
            sustain: -1,
            scales: [128, 128, 0, 128],
            lfo: [0; 5],
            hold: -1,
            loop_empty: false,
            coef: Vec::new(),
            weights: Vec::new(),
            has_steps: false,
        };
        c.prepare();
        c
    }

    /// Reads one curve of `kind`. A leading kind that is not the expected one is not read further (the next curve
    /// starts after those four bytes) and the defaults stay. `None` when the stream ends.
    pub fn read(r: &mut Reader, kind: i32) -> Option<Curve> {
        let k = r.i32()?;
        if k != kind {
            return Some(Curve::default_of(kind));
        }
        let version = r.i32()?;
        if !(0..=3).contains(&version) {
            return None;
        }
        let n = r.i32()?;
        if !(0..=100_000).contains(&n) {
            return None;
        }
        let mut points = Vec::with_capacity(n as usize);
        let mut prev = 0.0f32;
        for _ in 0..n {
            let mut p = Point::default();
            if version >= 2 {
                p.dist = r.f64()? as f32;
                p.level = r.f64()? as f32;
            } else {
                p.dist = r.f32()?;
                p.level = r.f32()?;
            }
            p.tension = r.f32()?;
            if version >= 1 {
                let b = r.bytes(4)?;
                p.mode = b[0];
                p.step = b[1];
            }
            if p.level.is_nan() {
                p.level = prev;
            }
            prev = p.level;
            points.push(p);
        }
        let flags = r.i32()? as u8;
        let enabled = r.i32()? != 0;
        let decay = r.i32()?;
        let loop_start = r.i32()?;
        let sustain = r.i32()?;
        let mut c = Curve::default_of(kind);
        c.points = points;
        (c.flags, c.enabled, c.decay, c.loop_start, c.sustain) =
            (flags, enabled, decay, loop_start, sustain);
        if kind == ENVELOPE {
            for v in c.scales.iter_mut() {
                *v = r.i32()?;
            }
        } else if kind == LFO {
            for v in c.lfo[..4].iter_mut() {
                *v = r.i32()?;
            }
            if version >= 3 {
                c.lfo[4] = r.i32()?;
            }
        }
        if c.points.is_empty() {
            c.points.push(Point::default());
        }
        Some(c)
    }

    /// Writes the curve as curve version 3, the layout [`Curve::read`] reads (spec plugins/citrus.md §4).
    pub fn write(&self, w: &mut Vec<u8>) {
        let int = |w: &mut Vec<u8>, v: i32| w.extend_from_slice(&v.to_le_bytes());
        int(w, self.kind);
        int(w, 3);
        int(w, self.points.len() as i32);
        for p in &self.points {
            w.extend_from_slice(&f64::from(p.dist).to_le_bytes());
            w.extend_from_slice(&f64::from(p.level).to_le_bytes());
            w.extend_from_slice(&p.tension.to_le_bytes());
            w.extend_from_slice(&[p.mode, p.step, 0, 0]);
        }
        for v in [
            i32::from(self.flags),
            i32::from(self.enabled),
            self.decay,
            self.loop_start,
            self.sustain,
        ] {
            int(w, v);
        }
        let tail: &[i32] = match self.kind {
            ENVELOPE => &self.scales,
            LFO => &self.lfo,
            _ => &[],
        };
        for &v in tail {
            int(w, v);
        }
    }

    /// What Sytrus keeps of a curve when it is loaded (spec "What the owner keeps", "Fitting a map"), then the
    /// preparation.
    pub fn keep_sytrus(&mut self) {
        let n = self.points.len() as i32;
        let valid = |m: i32| if (0..n).contains(&m) { m } else { -1 };
        self.decay = valid(self.decay);
        self.loop_start = valid(self.loop_start);
        self.sustain = valid(self.sustain);
        match self.kind {
            LFO => self.decay = -1,
            MAP => {
                (self.decay, self.loop_start, self.sustain) = (-1, -1, -1);
                for p in self.points.iter_mut() {
                    p.step = 0;
                }
                self.fit_map();
            }
            _ => {}
        }
        self.prepare();
    }

    /// What Love Philter keeps of a curve when it is loaded (spec "What the owner keeps"): patterns and LFOs keep the
    /// loop start and the sustain point, maps no marker; no point keeps its step byte. Then the preparation.
    pub fn keep_love_philter(&mut self) {
        let n = self.points.len() as i32;
        let valid = |m: i32| if (0..n).contains(&m) { m } else { -1 };
        self.decay = -1;
        self.loop_start = valid(self.loop_start);
        self.sustain = valid(self.sustain);
        if self.kind == MAP {
            (self.loop_start, self.sustain) = (-1, -1);
        }
        for p in self.points.iter_mut() {
            p.step = 0;
        }
        self.prepare();
    }

    /// Fitting a map to the length 1.
    fn fit_map(&mut self) {
        if self.points[0].dist > 0.0 {
            let first = Point {
                dist: 0.0,
                level: self.points[0].level,
                ..Point::default()
            };
            self.points.insert(0, first);
        }
        let total: f64 = self.points.iter().map(|p| f64::from(p.dist)).sum();
        if total > 0.0 && total != 1.0 {
            let k = 1.0 / total;
            for p in self.points.iter_mut() {
                p.dist = s(f64::from(p.dist) * k);
            }
        } else if total == 0.0 {
            let last = self.points[self.points.len() - 1].level;
            self.points.push(Point {
                dist: 1.0,
                level: last,
                ..Point::default()
            });
        }
    }

    /// The preparation (spec "Preparing a curve").
    pub fn prepare(&mut self) {
        for p in self.points.iter_mut() {
            if p.dist < 0.0 {
                p.dist = 0.0;
            }
        }
        let n = self.points.len();
        self.hold = if self.sustain >= 0 {
            self.sustain
        } else if self.loop_start >= 0 {
            n as i32 - 1
        } else {
            -1
        };
        self.loop_empty = false;
        if self.hold >= 0 && self.loop_start >= 0 {
            let to = |m: i32| -> f64 {
                self.points[..=(m as usize)]
                    .iter()
                    .map(|p| f64::from(p.dist))
                    .sum()
            };
            if to(self.hold) - to(self.loop_start) <= 0.0 {
                self.loop_empty = true;
            }
        }
        self.coef = (0..n)
            .map(|i| {
                if i == 0 {
                    ([0.0; 3], true)
                } else {
                    self.coefficients(i)
                }
            })
            .collect();
        self.weights = self.offset_weights();
        self.has_steps = !self.loop_empty
            && self
                .points
                .iter()
                .enumerate()
                .any(|(i, p)| p.step != 0 && (self.sustain < 0 || i as i32 <= self.sustain));
    }

    fn coefficients(&self, i: usize) -> ([f32; 3], bool) {
        let p = self.points[i];
        let t = p.tension;
        let zero = t == 0.0;
        let count = || {
            let reach = s(1.0 - f64::from(t.abs()) * 0.6);
            let n = round(f64::from(s((f64::from(reach) * 1_000_001f64.ln()).exp() - 1.0)) * 0.001);
            let side: f32 = if t < 0.0 { -1.0 } else { 1.0 };
            (n, side)
        };
        match p.mode {
            0 | 1 => {
                let v = s((f64::from(t.abs()) * 1_000_001f64.ln()).exp() - 1.0);
                let e = Expo::new(if t < 0.0 { -v } else { v });
                ([e.c0, e.c1, e.c2], zero)
            }
            3 => {
                let (n, side) = count();
                let k = (n + 1 + i64::from(t >= 0.0)) as f32;
                ([k, 1.0 / (k - side), side * 0.5], false)
            }
            4 => {
                let (n, _) = count();
                let c0 = (n + 1) as f32;
                ([c0, 1.0 / c0, 0.0], false)
            }
            5 => {
                let (n, side) = count();
                ([((n + 1) * 2) as f32, 0.0, side * 0.5], false)
            }
            6 => {
                let (n, _) = count();
                ([s(n as f64 + 0.5), 6.283_185_5, 0.0], n == 0 && t > 0.0)
            }
            7 | 8 => ([t, 0.0, 0.0], zero),
            9 => ([t.abs(), 0.0, 0.0], zero),
            10 => self.smooth(i),
            11 | 12 => {
                let a = (f64::from(t.abs()) * 0.9).max(W16);
                let b = 1.0 - a;
                let c0 = s(1.0 - (b * b) * b);
                let mut c1 = (1.0 - c0) / c0;
                let mut c2 = c1;
                if t > 0.0 {
                    c1 = -c1;
                    c2 = c1 - 1.0;
                }
                if p.mode == 12 {
                    c1 *= 0.5;
                    c2 *= 0.5;
                }
                ([c0, c1, c2], zero)
            }
            _ => ([0.0; 3], false),
        }
    }

    /// Mode 10's coefficients, looking at the neighbouring points (and round a loop).
    fn smooth(&self, i: usize) -> ([f32; 3], bool) {
        let n = self.points.len() as i64;
        let (l, h) = (i64::from(self.loop_start), i64::from(self.hold));
        let inside = l >= 0 && h >= 0 && l + 1 < h && (l as usize) < i && i as i64 <= h;
        let fold = |mut k: i64| -> i64 {
            if inside {
                let span = h - l;
                while k < l + 1 {
                    k += span;
                }
                while k > h {
                    k -= span;
                }
            }
            k
        };
        let at = |k: i64| -> Option<Point> {
            if (0..n).contains(&k) {
                Some(self.points[k as usize])
            } else {
                None
            }
        };
        let me = self.points[i];
        let Some(prev) = at(fold(i as i64 - 1)) else {
            return ([0.0; 3], true);
        };
        let (y0, y1) = (f64::from(prev.level), f64::from(me.level));
        let len = f64::from(me.dist).max(TINY24);
        let rise = y1 - y0;
        if rise.abs() < TINY24 {
            return ([0.0; 3], true);
        }
        let (mut before, mut back) = (y0, 1.0);
        if prev.mode == 10 {
            back = f64::from(prev.dist) / len;
            if let Some(pp) = at(fold(i as i64 - 2)) {
                before = f64::from(pp.level);
            }
        }
        let (mut after, mut ahead) = (y1, 1.0);
        if let Some(nx) = at(fold(i as i64 + 1)).filter(|p| p.mode == 10) {
            ahead = f64::from(nx.dist) / len;
            after = f64::from(nx.level);
        }
        let (back, ahead) = (s(back.max(TINY24)), s(ahead.max(TINY24)));
        let s_out = s(((after - y0) / rise - 1.0) / f64::from(ahead));
        let s_in = s(-((before - y0) / rise) / f64::from(back));
        let c0 = if s_out > 0.0 {
            let w = ahead * 2.0 + 1.0;
            s_out * (w + ahead + 2.0) / (w * s_out + (ahead + 2.0))
        } else {
            s_out * (ahead + 2.0) / (ahead + 2.0)
        };
        let c1 = if s_in > 0.0 {
            let w = back * 2.0 + 1.0;
            s_in * (back + 2.0 + w) / ((back + 2.0) + w * s_in)
        } else {
            s_in * (back + 2.0) / (back + 2.0)
        };
        let c2 = s(1.0 - f64::from(me.tension.abs()));
        ([c0, c1, c2], false)
    }

    fn offset_weights(&self) -> Vec<f32> {
        let n = self.points.len();
        let last = n as i32 - 1;
        let a = self.decay.max(0);
        let sp = if self.sustain >= 0 {
            self.sustain
        } else {
            last
        };
        let d = if self.loop_start >= 0 {
            self.loop_start
        } else {
            sp
        };
        let sum = |from: i32, to: i32| -> f64 {
            (from..=to)
                .filter(|&k| k >= 0 && k <= last)
                .map(|k| f64::from(self.points[k as usize].dist))
                .sum()
        };
        let div = |x: f64| if x > W16 { x } else { W16 };
        let big_a = div(sum(0, a));
        let big_d = div(sum(a + 1, d));
        let big_r = div(sum(sp + 1, last));
        let mut left = sum(0, a);
        let mut w = vec![0f32; n];
        for (i, p) in self.points.iter().enumerate() {
            let i = i as i32;
            let dist = f64::from(p.dist);
            if i < a {
                w[i as usize] = s((left - dist) / big_a);
                left -= dist;
            } else if i == a {
                w[i as usize] = 0.0;
                left = 0.0;
                if i == sp {
                    left = sum(sp + 1, last);
                }
            } else if i <= sp {
                left += dist;
                w[i as usize] = if i <= d { s(left / big_d) } else { 1.0 };
                if i == sp {
                    left = sum(sp + 1, last);
                }
            } else {
                w[i as usize] = s((left - dist) / big_r);
                left -= dist;
            }
        }
        w
    }

    /// A point's level for a walk carrying the offset `o`, minus `centre`; `limit` keeps it within 0..1.
    #[inline]
    pub fn level(&self, i: usize, o: f32, centre: f64, limit: bool) -> f64 {
        let y = f64::from(self.points[i].level);
        let v = if o == 0.0 {
            y
        } else {
            let v = y + f64::from(self.weights[i] * o);
            if limit { v.clamp(0.0, 1.0) } else { v }
        };
        v - centre
    }

    /// `progress(x)` of the segment that ends on point `i`, rounded to single.
    pub fn progress(&self, i: usize, x: f64) -> f32 {
        let p = self.points[i];
        let ([c0, c1, c2], straight) = self.coef[i];
        let t = p.tension;
        if straight && matches!(p.mode, 0 | 1 | 6 | 7 | 8 | 9 | 10 | 11 | 12) {
            return s(x);
        }
        let (c0d, c1d, c2d) = (f64::from(c0), f64::from(c1), f64::from(c2));
        let e = Expo { c0, c1, c2 };
        let r = match p.mode {
            0 => e.eval(x),
            1 => {
                if x < 0.5 {
                    e.eval(x * 2.0) * 0.5
                } else {
                    1.0 - e.eval((1.0 - x) * 2.0) * 0.5
                }
            }
            2 => 0.0,
            3 => return (round(x * c0d - c2d) as f32) * c1,
            4 => {
                let a = x * c0d - 0.5;
                let k = round(a - 0.5) as f64;
                let mut d = (a - k) * 2.0 - 1.0;
                if t < 0.0 {
                    let e = 1.0 - d.abs();
                    let m = 1.0 - (e * e) * e;
                    d = if d.is_sign_negative() { -m } else { m };
                } else {
                    d = (d * d) * d;
                }
                (k + d * 0.5 + 1.0) * c1d
            }
            5 => (round(x * c0d - c2d) & 1) as f64,
            6 => {
                if t < 0.0 {
                    (((x * c0d + 0.75) * c1d).sin() + 1.0) * 0.5
                } else {
                    let a = x * c0d - 0.5;
                    ((a - round(a - 0.5) as f64) * 2.0 - 1.0).abs()
                }
            }
            7 => curve2(x, t, c0d),
            8 => {
                if x < 0.5 {
                    curve2(x * 2.0, t, c0d) * 0.5
                } else {
                    1.0 - curve2((1.0 - x) * 2.0, t, c0d) * 0.5
                }
            }
            9 => {
                let q = x * 1.570_796_370_506_286_6;
                let h = if t > 0.0 { q.sin() } else { 1.0 - q.cos() };
                x - (x - h) * c0d
            }
            10 => {
                let x2 = x * x;
                x + ((((3.0 * x2 - (2.0 * x2) * x) + (x2 * (x - 1.0)) * c0d)
                    + ((x * (x - 1.0)) * (x - 1.0)) * c1d)
                    - x)
                    * c2d
            }
            11 => {
                let u = if t < 0.0 { x } else { 1.0 - x };
                c1d / (1.0 - c0d * u) - c2d
            }
            12 => {
                if x < 0.5 {
                    let u = if t < 0.0 { x * 2.0 } else { 1.0 - x * 2.0 };
                    c1d / (1.0 - c0d * u) - c2d
                } else {
                    let a = (1.0 - x) * 2.0;
                    let u = if t < 0.0 { a } else { 1.0 - a };
                    (1.0 - c1d / (1.0 - c0d * u)) + c2d
                }
            }
            _ => 0.0,
        };
        s(r)
    }

    /// The summed distances of points `0..=m`.
    pub fn time_to(&self, m: usize) -> f64 {
        self.points[..=m.min(self.points.len() - 1)]
            .iter()
            .map(|p| f64::from(p.dist))
            .sum()
    }

    /// True when every point has one level.
    pub fn is_flat(&self) -> bool {
        self.points.iter().all(|p| p.level == self.points[0].level)
    }
}

/// Mode 7's `x - (u^6 - u) * c0`.
#[inline]
fn curve2(x: f64, t: f32, c0: f64) -> f64 {
    let u = if t > 0.0 { 1.0 - x } else { x };
    let u3 = u * u * u;
    x - (u3 * u3 - u) * c0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(points: &[(f32, f32, u8, f32)], decay: i32, sustain: i32) -> Curve {
        let mut c = Curve::default_of(ENVELOPE);
        c.points = points
            .iter()
            .map(|&(dist, level, mode, tension)| Point {
                dist,
                level,
                tension,
                mode,
                step: 0,
            })
            .collect();
        (c.enabled, c.decay, c.sustain) = (true, decay, sustain);
        c.keep_sytrus();
        c
    }

    #[test]
    fn a_straight_attack_rises_by_its_step() {
        let c = env(&[(0.0, 0.0, 0, 0.0), (1.0, 1.0, 0, 0.0)], -1, -1);
        let mut w = Walk::new(&c, 0.25, 0.0, true);
        w.advance(&c, 0.0);
        assert_eq!(w.out, 0.0);
        w.advance(&c, 1.0);
        assert_eq!(w.out, 0.25);
        w.advance(&c, 1.0);
        assert_eq!(w.out, 0.5);
        for _ in 0..3 {
            w.advance(&c, 1.0);
        }
        assert!(w.finished());
        assert_eq!(w.out, 1.0);
    }

    #[test]
    fn a_sustain_point_holds_until_note_off() {
        let c = env(
            &[(0.0, 0.0, 0, 0.0), (0.5, 1.0, 0, 0.0), (0.5, 0.0, 0, 0.0)],
            -1,
            1,
        );
        let mut w = Walk::new(&c, 0.25, 0.0, true);
        for _ in 0..10 {
            w.advance(&c, 1.0);
        }
        assert_eq!(w.out, 1.0);
        assert!(!w.finished());
        w.release(&c);
        w.advance(&c, 1.0);
        assert_eq!(w.out, 0.5);
        w.advance(&c, 1.0);
        w.advance(&c, 1.0);
        assert!(w.finished());
    }

    #[test]
    fn the_lfo_starts_at_the_rising_zero() {
        let mut c = Curve::default_of(LFO);
        c.points[0].level = 1.0;
        c.lfo = [32768, 0, 0, 0, 0];
        c.enabled = true;
        c.keep_sytrus();
        let sh = LfoShape::new(&c, 1.0);
        assert!(sh.wave(sh.start).abs() < 1e-6);
        assert!(sh.wave(0) > 0.99);
    }
}
