// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Reorderable stereo effects. Storage is allocated only during construction.
//! Processing, resetting and changing settings never allocate or take locks.

use std::f32::consts::{PI, TAU};
use std::f64::consts::TAU as TAU64;

pub const COUNT: usize = 7;
pub const ORDER_COUNT: i32 = 5040;

/// The stable order of the effect identifiers in a saved permutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Distortion,
    Chorus,
    Phaser,
    Delay,
    Reverb,
    Eq,
    Compressor,
}

impl Kind {
    pub const ALL: [Self; COUNT] =
        [Self::Distortion, Self::Chorus, Self::Phaser, Self::Delay, Self::Reverb, Self::Eq, Self::Compressor];
}

/// Decode a lexicographic permutation rank. Out-of-range host values are clamped.
pub fn order_from_index(index: i32) -> [Kind; COUNT] {
    const FACTORIALS: [usize; COUNT] = [720, 120, 24, 6, 2, 1, 1];
    let mut rank = index.clamp(0, ORDER_COUNT - 1) as usize;
    let mut available = Kind::ALL;
    let mut order = Kind::ALL;
    for (i, divisor) in FACTORIALS.into_iter().enumerate() {
        let selected = rank / divisor;
        rank %= divisor;
        order[i] = available[selected];
        available.copy_within(selected + 1..COUNT - i, selected);
    }
    order
}

/// Encode a permutation. Invalid orders fall back to the default order.
pub fn order_index(order: [Kind; COUNT]) -> i32 {
    const FACTORIALS: [usize; COUNT] = [720, 120, 24, 6, 2, 1, 1];
    let mut available = Kind::ALL;
    let mut rank = 0;
    for (i, kind) in order.into_iter().enumerate() {
        let Some(selected) = available[..COUNT - i].iter().position(|candidate| *candidate == kind) else {
            return 0;
        };
        rank += selected * FACTORIALS[i];
        available.copy_within(selected + 1..COUNT - i, selected);
    }
    rank as i32
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Lexicographic rank of the effect permutation.
    pub order: u16,
    pub distortion_mix: f32,
    pub distortion_drive: f32,
    pub chorus_mix: f32,
    pub chorus_rate: f32,
    pub chorus_depth: f32,
    pub phaser_mix: f32,
    pub phaser_rate: f32,
    pub phaser_depth: f32,
    pub phaser_feedback: f32,
    pub delay_mix: f32,
    pub delay_time: f32,
    pub delay_feedback: f32,
    pub ping_pong: bool,
    pub reverb_mix: f32,
    pub reverb_size: f32,
    pub reverb_damping: f32,
    pub eq_mix: f32,
    pub eq_low: f32,
    pub eq_mid: f32,
    pub eq_high: f32,
    pub compressor_mix: f32,
    pub compressor_threshold: f32,
    pub compressor_ratio: f32,
    pub compressor_attack: f32,
    pub compressor_release: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            order: 0,
            distortion_mix: 0.0,
            distortion_drive: 4.0,
            chorus_mix: 0.0,
            chorus_rate: 0.8,
            chorus_depth: 0.5,
            phaser_mix: 0.0,
            phaser_rate: 0.7,
            phaser_depth: 0.6,
            phaser_feedback: 0.3,
            delay_mix: 0.0,
            delay_time: 0.25,
            delay_feedback: 0.35,
            ping_pong: false,
            reverb_mix: 0.0,
            reverb_size: 0.65,
            reverb_damping: 0.4,
            eq_mix: 0.0,
            eq_low: 0.0,
            eq_mid: 0.0,
            eq_high: 0.0,
            compressor_mix: 0.0,
            compressor_threshold: -18.0,
            compressor_ratio: 4.0,
            compressor_attack: 0.01,
            compressor_release: 0.15,
        }
    }
}

impl Settings {
    fn sanitized(self) -> Self {
        let defaults = Self::default();
        let limit = |x: f32, fallback: f32, lo: f32, hi: f32| {
            if x.is_finite() { x.clamp(lo, hi) } else { fallback }
        };
        Self {
            order: self.order.min((ORDER_COUNT - 1) as u16),
            distortion_mix: limit(self.distortion_mix, defaults.distortion_mix, 0.0, 1.0),
            distortion_drive: limit(self.distortion_drive, defaults.distortion_drive, 1.0, 32.0),
            chorus_mix: limit(self.chorus_mix, defaults.chorus_mix, 0.0, 1.0),
            chorus_rate: limit(self.chorus_rate, defaults.chorus_rate, 0.1, 5.0),
            chorus_depth: limit(self.chorus_depth, defaults.chorus_depth, 0.0, 1.0),
            phaser_mix: limit(self.phaser_mix, defaults.phaser_mix, 0.0, 1.0),
            phaser_rate: limit(self.phaser_rate, defaults.phaser_rate, 0.05, 5.0),
            phaser_depth: limit(self.phaser_depth, defaults.phaser_depth, 0.0, 1.0),
            phaser_feedback: limit(self.phaser_feedback, defaults.phaser_feedback, -0.85, 0.85),
            delay_mix: limit(self.delay_mix, defaults.delay_mix, 0.0, 1.0),
            delay_time: limit(self.delay_time, defaults.delay_time, 0.01, 1.5),
            delay_feedback: limit(self.delay_feedback, defaults.delay_feedback, 0.0, 0.9),
            ping_pong: self.ping_pong,
            reverb_mix: limit(self.reverb_mix, defaults.reverb_mix, 0.0, 1.0),
            reverb_size: limit(self.reverb_size, defaults.reverb_size, 0.1, 0.95),
            reverb_damping: limit(self.reverb_damping, defaults.reverb_damping, 0.0, 0.95),
            eq_mix: limit(self.eq_mix, defaults.eq_mix, 0.0, 1.0),
            eq_low: limit(self.eq_low, defaults.eq_low, -12.0, 12.0),
            eq_mid: limit(self.eq_mid, defaults.eq_mid, -12.0, 12.0),
            eq_high: limit(self.eq_high, defaults.eq_high, -12.0, 12.0),
            compressor_mix: limit(self.compressor_mix, defaults.compressor_mix, 0.0, 1.0),
            compressor_threshold: limit(self.compressor_threshold, defaults.compressor_threshold, -36.0, 0.0),
            compressor_ratio: limit(self.compressor_ratio, defaults.compressor_ratio, 1.0, 20.0),
            compressor_attack: limit(self.compressor_attack, defaults.compressor_attack, 0.001, 0.1),
            compressor_release: limit(self.compressor_release, defaults.compressor_release, 0.02, 1.0),
        }
    }
}

/// A stereo delay line. Clearing only invalidates previously written samples.
struct Line {
    frames: Vec<[f32; 2]>,
    write: usize,
    valid: usize,
}

impl Line {
    fn new(max_samples: usize) -> Self {
        Self { frames: vec![[0.0; 2]; max_samples + 3], write: 0, valid: 0 }
    }

    fn clear(&mut self) {
        self.write = 0;
        self.valid = 0;
    }

    fn read(&self, channel: usize, delay: f32) -> f32 {
        let delay = delay.clamp(1.0, (self.frames.len() - 2) as f32);
        let whole = delay as usize;
        let frac = delay - whole as f32;
        let sample = |ago: usize| {
            if ago > self.valid {
                return 0.0;
            }
            let index = (self.write + self.frames.len() - ago) % self.frames.len();
            self.frames[index][channel]
        };
        let a = sample(whole);
        a + frac * (sample(whole + 1) - a)
    }

    fn push(&mut self, frame: [f32; 2]) {
        self.frames[self.write] = frame;
        self.write = (self.write + 1) % self.frames.len();
        self.valid = (self.valid + 1).min(self.frames.len() - 1);
    }
}

/// A fixed-length delay used by one branch of the reverb feedback network.
struct ReverbLine {
    samples: Vec<f32>,
    write: usize,
    valid: usize,
    damped: f32,
}

impl ReverbLine {
    fn new(length: usize) -> Self {
        Self { samples: vec![0.0; length.max(1)], write: 0, valid: 0, damped: 0.0 }
    }

    fn clear(&mut self) {
        self.write = 0;
        self.valid = 0;
        self.damped = 0.0;
    }

    fn read(&mut self, damping: f32) -> f32 {
        let value = if self.valid == self.samples.len() { self.samples[self.write] } else { 0.0 };
        self.damped += (1.0 - damping) * (value - self.damped);
        self.damped
    }

    fn push(&mut self, value: f32) {
        self.samples[self.write] = value;
        self.write = (self.write + 1) % self.samples.len();
        self.valid = (self.valid + 1).min(self.samples.len());
    }
}

fn mix(dry: [f32; 2], wet: [f32; 2], amount: f32) -> [f32; 2] {
    [dry[0] + amount * (wet[0] - dry[0]), dry[1] + amount * (wet[1] - dry[1])]
}

fn audible(frame: [f32; 2]) -> bool {
    frame[0].abs().max(frame[1].abs()) > 1e-7
}

fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

fn allpass_coefficient(rate: f32, frequency: f32) -> f32 {
    let tangent = (PI * frequency.min(rate * 0.45) / rate).tan();
    (tangent - 1.0) / (tangent + 1.0)
}

#[derive(Clone, Copy)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
}

impl Biquad {
    fn eq(rate: f32, frequency: f64, gain: f32, band: usize) -> Self {
        let rate = f64::from(rate);
        let w = TAU64 * frequency.min(rate * 0.4) / rate;
        let (sin, cos) = w.sin_cos();
        let a = 10.0_f64.powf(f64::from(gain) / 40.0);
        // RBJ low/high shelves and a fixed-Q bell.
        let (b, denominator) = if band == 1 {
            let alpha = sin / 1.6;
            ([1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a])
        } else {
            let beta = 2.0 * a.sqrt() * sin / 2.0_f64.sqrt();
            let plus = a + 1.0;
            let minus = a - 1.0;
            if band == 0 {
                (
                    [a * (plus - minus * cos + beta), 2.0 * a * (minus - plus * cos), a * (plus - minus * cos - beta)],
                    [plus + minus * cos + beta, -2.0 * (minus + plus * cos), plus + minus * cos - beta],
                )
            } else {
                (
                    [a * (plus + minus * cos + beta), -2.0 * a * (minus + plus * cos), a * (plus + minus * cos - beta)],
                    [plus - minus * cos + beta, 2.0 * (minus - plus * cos), plus - minus * cos - beta],
                )
            }
        };
        Self {
            b: b.map(|coefficient| (coefficient / denominator[0]) as f32),
            a: [(denominator[1] / denominator[0]) as f32, (denominator[2] / denominator[0]) as f32],
        }
    }

    fn smooth(&mut self, target: Self, step: f32) {
        for (current, target) in self.b.iter_mut().zip(target.b) {
            *current += step * (target - *current);
        }
        for (current, target) in self.a.iter_mut().zip(target.a) {
            *current += step * (target - *current);
        }
    }

    fn process(self, state: &mut [f32; 2], input: f32) -> f32 {
        let out = self.b[0] * input + state[0];
        state[0] = self.b[1] * input - self.a[0] * out + state[1];
        state[1] = self.b[2] * input - self.a[1] * out;
        out
    }
}

#[derive(Clone, Copy)]
struct Derived {
    eq: [Biquad; 3],
    threshold: f32,
    attack: f32,
    release: f32,
}

impl Derived {
    fn new(rate: f32, settings: Settings) -> Self {
        Self {
            eq: [
                Biquad::eq(rate, 200.0, settings.eq_low, 0),
                Biquad::eq(rate, 1000.0, settings.eq_mid, 1),
                Biquad::eq(rate, 4000.0, settings.eq_high, 2),
            ],
            threshold: db_to_gain(settings.compressor_threshold),
            attack: 1.0 - (-1.0 / (settings.compressor_attack * rate)).exp(),
            release: 1.0 - (-1.0 / (settings.compressor_release * rate)).exp(),
        }
    }

    fn smooth(&mut self, target: Self, step: f32) {
        for (current, target) in self.eq.iter_mut().zip(target.eq) {
            current.smooth(target, step);
        }
        self.threshold += step * (target.threshold - self.threshold);
        self.attack += step * (target.attack - self.attack);
        self.release += step * (target.release - self.release);
    }
}

/// All history and scratch storage is instance-local and prepared off the audio thread.
pub struct Effects {
    rate: f32,
    step: f32,
    current: Settings,
    target: Settings,
    derived: Derived,
    target_derived: Derived,
    order: [Kind; COUNT],
    order_index: u16,
    target_order: [Kind; COUNT],
    order_fade: f32,
    order_fade_step: f32,
    chorus_phase: f32,
    phaser_phase: f32,
    chorus: Line,
    delay: Line,
    reverb: [ReverbLine; 4],
    reverb_tail: usize,
    phaser_state: [[f32; 4]; 2],
    phaser_feedback: [f32; 2],
    phaser_range: [f32; 2],
    eq_state: [[[f32; 2]; 3]; 2],
    envelope: f32,
    tails: [usize; COUNT],
    enabled: [bool; COUNT],
}

impl Effects {
    pub fn new(rate: f64, settings: Settings) -> Self {
        let rate = if rate.is_finite() { rate.clamp(8000.0, 384000.0) as f32 } else { 48000.0 };
        let settings = settings.sanitized();
        let derived = Derived::new(rate, settings);
        let order = order_from_index(i32::from(settings.order));
        let lengths = [0.0297, 0.0371, 0.0411, 0.0533].map(|seconds| (rate * seconds).round() as usize);
        Self {
            rate,
            step: 1.0 - (-1.0 / (rate * 0.01)).exp(),
            current: settings,
            target: settings,
            derived,
            target_derived: derived,
            order,
            order_index: settings.order,
            target_order: order,
            order_fade: 1.0,
            order_fade_step: 1.0 / (rate * 0.012),
            chorus_phase: 0.0,
            phaser_phase: 0.0,
            chorus: Line::new((rate * 0.016).ceil() as usize),
            delay: Line::new((rate * 1.5).ceil() as usize),
            reverb: lengths.map(ReverbLine::new),
            reverb_tail: *lengths.iter().max().unwrap_or(&1),
            phaser_state: [[0.0; 4]; 2],
            phaser_feedback: [0.0; 2],
            phaser_range: [allpass_coefficient(rate, 180.0), allpass_coefficient(rate, 3000.0)],
            eq_state: [[[0.0; 2]; 3]; 2],
            envelope: 0.0,
            tails: [0; COUNT],
            enabled: [false; COUNT],
        }
    }

    fn clear_kind(&mut self, kind: Kind) {
        self.tails[kind as usize] = 0;
        self.enabled[kind as usize] = false;
        match kind {
            Kind::Distortion => {}
            Kind::Chorus => {
                self.chorus.clear();
                self.chorus_phase = 0.0;
            }
            Kind::Phaser => {
                self.phaser_state = [[0.0; 4]; 2];
                self.phaser_feedback = [0.0; 2];
                self.phaser_phase = 0.0;
            }
            Kind::Delay => self.delay.clear(),
            Kind::Reverb => self.reverb.iter_mut().for_each(ReverbLine::clear),
            Kind::Eq => self.eq_state = [[[0.0; 2]; 3]; 2],
            Kind::Compressor => self.envelope = 0.0,
        }
    }

    pub fn reset(&mut self, settings: Settings) {
        let settings = settings.sanitized();
        self.current = settings;
        self.target = settings;
        self.derived = Derived::new(self.rate, settings);
        self.target_derived = self.derived;
        self.order = order_from_index(i32::from(settings.order));
        self.order_index = settings.order;
        self.target_order = self.order;
        self.order_fade = 1.0;
        for kind in Kind::ALL {
            self.clear_kind(kind);
        }
    }

    /// Apply a host block's settings. No buffers are resized here.
    pub fn set(&mut self, settings: Settings) {
        let settings = settings.sanitized();
        if settings == self.target {
            return;
        }
        if settings.order != self.target.order {
            self.target_order = order_from_index(i32::from(settings.order));
        }
        self.target_derived = Derived::new(self.rate, settings);
        self.target = settings;
    }

    pub fn active(&self) -> bool {
        self.tails.iter().any(|tail| *tail != 0)
    }

    /// Fade the chain to dry before changing its order, keeping every unit's
    /// history. A new request replaces the pending order. Returning to the
    /// current order reverses the fade immediately.
    fn advance_order(&mut self) -> f32 {
        if self.order_index != self.target.order {
            self.order_fade = (self.order_fade - self.order_fade_step).max(0.0);
            if self.order_fade == 0.0 {
                self.order = self.target_order;
                self.order_index = self.target.order;
            }
        } else {
            self.order_fade = (self.order_fade + self.order_fade_step).min(1.0);
        }
        // Smoothstep gives the dry/wet blend a zero slope at both ends.
        self.order_fade * self.order_fade * (3.0 - 2.0 * self.order_fade)
    }

    fn smooth(&mut self) {
        let s = &mut self.current;
        let t = self.target;
        let step = self.step;
        macro_rules! smooth {
            ($($field:ident),+ $(,)?) => {
                $(s.$field += step * (t.$field - s.$field);)+
            };
        }
        smooth!(
            distortion_mix,
            distortion_drive,
            chorus_mix,
            chorus_rate,
            chorus_depth,
            phaser_mix,
            phaser_rate,
            phaser_depth,
            phaser_feedback,
            delay_mix,
            delay_time,
            delay_feedback,
            reverb_mix,
            reverb_size,
            reverb_damping,
            eq_mix,
            eq_low,
            eq_mid,
            eq_high,
            compressor_mix,
            compressor_threshold,
            compressor_ratio,
            compressor_attack,
            compressor_release
        );
        // Exponential smoothing otherwise never reaches an exact bypass.
        for (current, target) in [
            (&mut s.distortion_mix, t.distortion_mix),
            (&mut s.chorus_mix, t.chorus_mix),
            (&mut s.phaser_mix, t.phaser_mix),
            (&mut s.delay_mix, t.delay_mix),
            (&mut s.reverb_mix, t.reverb_mix),
            (&mut s.eq_mix, t.eq_mix),
            (&mut s.compressor_mix, t.compressor_mix),
        ] {
            if target == 0.0 && *current < 1e-5 {
                *current = 0.0;
            }
        }
        s.ping_pong = t.ping_pong;
        s.order = t.order;
        self.derived.smooth(self.target_derived, step);
    }

    fn touch(&mut self, kind: Kind, input: [f32; 2], wet: [f32; 2], length: usize) {
        let tail = &mut self.tails[kind as usize];
        *tail = tail.saturating_sub(1);
        if audible(input) || audible(wet) {
            *tail = (*tail).max(length);
        }
    }

    fn chorus(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let modulation = 0.006 * s.chorus_depth * (self.chorus_phase * TAU).sin();
        let wet = [
            self.chorus.read(0, (0.008 + modulation) * self.rate),
            self.chorus.read(1, (0.008 - modulation) * self.rate),
        ];
        self.chorus.push(input);
        self.chorus_phase = (self.chorus_phase + s.chorus_rate / self.rate).fract();
        self.touch(Kind::Chorus, input, wet, (self.rate * 0.016).ceil() as usize);
        mix(input, wet, s.chorus_mix)
    }

    fn phaser(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let lfo = (self.phaser_phase * TAU).sin();
        self.phaser_phase = (self.phaser_phase + s.phaser_rate / self.rate).fract();
        let mut wet = [0.0; 2];
        for channel in 0..2 {
            let sweep = 0.5 + 0.5 * s.phaser_depth * if channel == 0 { lfo } else { -lfo };
            let coefficient = self.phaser_range[0] + sweep * (self.phaser_range[1] - self.phaser_range[0]);
            let mut value = input[channel] + s.phaser_feedback * self.phaser_feedback[channel];
            for state in &mut self.phaser_state[channel] {
                let output = coefficient * value + *state;
                *state = value - coefficient * output;
                value = output;
            }
            self.phaser_feedback[channel] = value;
            wet[channel] = value;
        }
        self.touch(Kind::Phaser, input, wet, (self.rate * 0.1) as usize);
        // Equal dry and all-pass signals produce the moving notches.
        mix(input, wet, s.phaser_mix)
    }

    fn delay(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let samples = s.delay_time * self.rate;
        let wet = [self.delay.read(0, samples), self.delay.read(1, samples)];
        let feedback = if s.ping_pong { [wet[1], wet[0]] } else { wet };
        self.delay.push([input[0] + s.delay_feedback * feedback[0], input[1] + s.delay_feedback * feedback[1]]);
        self.touch(Kind::Delay, input, wet, samples.ceil() as usize + 2);
        mix(input, wet, s.delay_mix)
    }

    fn reverb(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let delayed = self.reverb.each_mut().map(|line| line.read(s.reverb_damping));
        // Householder mixing is orthogonal. Feedback stays below unity.
        let common = delayed.iter().sum::<f32>() * 0.5;
        let injection = [(input[0] + input[1]) * 0.35, (input[0] - input[1]) * 0.35, input[1] * 0.5, -input[0] * 0.5];
        for (i, line) in self.reverb.iter_mut().enumerate() {
            line.push(injection[i] + s.reverb_size * (common - delayed[i]));
        }
        let wet = [(delayed[0] + delayed[2]) * 0.7, (delayed[1] + delayed[3]) * 0.7];
        self.touch(Kind::Reverb, input, wet, self.reverb_tail + 1);
        mix(input, wet, s.reverb_mix)
    }

    fn eq(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let mut wet = [0.0; 2];
        for ch in 0..2 {
            let mut value = input[ch];
            for (coefficient, state) in self.derived.eq.iter().zip(&mut self.eq_state[ch]) {
                value = coefficient.process(state, value);
            }
            wet[ch] = value;
        }
        self.touch(Kind::Eq, input, wet, (self.rate * 0.02) as usize);
        mix(input, wet, s.eq_mix)
    }

    fn compressor(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let peak = input[0].abs().max(input[1].abs());
        let coefficient = if peak > self.envelope { self.derived.attack } else { self.derived.release };
        self.envelope += coefficient * (peak - self.envelope);
        let gain = if self.envelope > self.derived.threshold {
            (self.envelope / self.derived.threshold).powf(s.compressor_ratio.recip() - 1.0)
        } else {
            1.0
        };
        mix(input, [input[0] * gain, input[1] * gain], s.compressor_mix)
    }

    /// Process one stereo frame without allocation or synchronization.
    pub fn process(&mut self, mut input: [f32; 2]) -> [f32; 2] {
        let bypassed = |s: Settings| {
            s.distortion_mix == 0.0
                && s.chorus_mix == 0.0
                && s.phaser_mix == 0.0
                && s.delay_mix == 0.0
                && s.reverb_mix == 0.0
                && s.eq_mix == 0.0
                && s.compressor_mix == 0.0
        };
        if bypassed(self.current) && bypassed(self.target) {
            self.current = self.target;
            self.derived = self.target_derived;
            self.order = self.target_order;
            self.order_index = self.target.order;
            self.order_fade = 1.0;
            return input;
        }
        let order_mix = self.advance_order();
        let dry = input;
        self.smooth();
        let s = self.current;
        for kind in self.order {
            let amount = match kind {
                Kind::Distortion => s.distortion_mix,
                Kind::Chorus => s.chorus_mix,
                Kind::Phaser => s.phaser_mix,
                Kind::Delay => s.delay_mix,
                Kind::Reverb => s.reverb_mix,
                Kind::Eq => s.eq_mix,
                Kind::Compressor => s.compressor_mix,
            };
            if amount == 0.0 {
                // Invalidate stored history when a unit reaches bypass.
                if self.enabled[kind as usize] {
                    self.clear_kind(kind);
                }
                continue;
            }
            self.enabled[kind as usize] = true;
            input = match kind {
                Kind::Distortion => {
                    let scale = s.distortion_drive.tanh().recip();
                    let wet = input.map(|sample| (sample * s.distortion_drive).tanh() * scale);
                    mix(input, wet, s.distortion_mix)
                }
                Kind::Chorus => self.chorus(input, s),
                Kind::Phaser => self.phaser(input, s),
                Kind::Delay => self.delay(input, s),
                Kind::Reverb => self.reverb(input, s),
                Kind::Eq => self.eq(input, s),
                Kind::Compressor => self.compressor(input, s),
            };
        }
        if order_mix == 1.0 {
            input
        } else if order_mix == 0.0 {
            dry
        } else {
            mix(dry, input, order_mix)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frame: usize, frequency: f32) -> [f32; 2] {
        let sample = (TAU * frequency * frame as f32 / 8000.0).sin() * 0.3;
        [sample, sample]
    }

    fn render(settings: Settings, frequency: f32, frames: usize) -> Vec<[f32; 2]> {
        let mut fx = Effects::new(8000.0, settings);
        (0..frames).map(|i| fx.process(tone(i, frequency))).collect()
    }

    fn rms(frames: &[[f32; 2]]) -> f32 {
        (frames.iter().map(|frame| frame[0] * frame[0]).sum::<f32>() / frames.len() as f32).sqrt()
    }

    #[test]
    fn every_order_round_trips_without_duplicates() {
        let mut seen = [[false; COUNT]; COUNT];
        for index in 0..ORDER_COUNT {
            let order = order_from_index(index);
            let mut present = [false; COUNT];
            for (position, kind) in order.into_iter().enumerate() {
                assert!(!present[kind as usize]);
                present[kind as usize] = true;
                seen[position][kind as usize] = true;
            }
            assert_eq!(order_index(order), index);
        }
        assert!(seen.into_iter().flatten().all(|value| value));
        assert_eq!(order_from_index(-1), Kind::ALL);
        assert_eq!(order_from_index(ORDER_COUNT), order_from_index(ORDER_COUNT - 1));
        assert_eq!(order_index([Kind::Chorus; COUNT]), 0);
    }

    #[test]
    fn bypass_is_exact_and_reset_removes_delayed_audio() {
        let mut fx = Effects::new(8000.0, Settings::default());
        for i in 0..1000 {
            let x = [i as f32 * 0.001, -0.25];
            assert_eq!(fx.process(x), x);
        }
        assert!(!fx.active());
        let settings = Settings { delay_mix: 1.0, delay_time: 0.01, ..Settings::default() };
        fx.reset(settings);
        fx.process([1.0, -1.0]);
        assert!(fx.active());
        fx.reset(settings);
        for _ in 0..200 {
            assert_eq!(fx.process([0.0; 2]), [0.0; 2]);
        }
        assert!(!fx.active());
    }

    #[test]
    fn ping_pong_delay_has_exact_timing_feedback_and_tail() {
        let settings =
            Settings { delay_mix: 1.0, delay_time: 0.01, delay_feedback: 0.5, ping_pong: true, ..Settings::default() };
        let mut fx = Effects::new(8000.0, settings);
        let output: Vec<_> = (0..4000).map(|i| fx.process(if i == 0 { [1.0, 0.0] } else { [0.0; 2] })).collect();
        for (i, expected) in [(80, [1.0, 0.0]), (160, [0.0, 0.5]), (240, [0.25, 0.0])] {
            for ch in 0..2 {
                assert!((output[i][ch] - expected[ch]).abs() < 1e-5, "{i}: {:?}", output[i]);
            }
        }
        assert!(!fx.active());
    }

    #[test]
    fn chorus_modulates_stereo_and_live_mix_is_smoothed() {
        let settings = Settings { chorus_mix: 1.0, chorus_rate: 3.0, chorus_depth: 1.0, ..Settings::default() };
        let output = render(settings, 440.0, 8000);
        let difference: f32 = output.iter().map(|frame| (frame[0] - frame[1]).abs()).sum();
        assert!(difference > 50.0, "stereo difference {difference}");
        let mut fx = Effects::new(8000.0, Settings::default());
        fx.set(settings);
        let first = fx.process([1.0, 1.0]);
        assert!(first[0] > 0.98 && first[0] < 1.0, "{first:?}");
    }

    #[test]
    fn distortion_and_order_change_the_signal() {
        let settings = Settings {
            distortion_mix: 1.0,
            distortion_drive: 8.0,
            eq_mix: 1.0,
            eq_low: 12.0,
            eq_mid: -6.0,
            ..Settings::default()
        };
        let mut reverse = Kind::ALL;
        reverse.swap(0, 5);
        let a = render(settings, 120.0, 2000);
        let b = render(Settings { order: order_index(reverse) as u16, ..settings }, 120.0, 2000);
        let difference: f32 = a.iter().zip(b).map(|(x, y)| (x[0] - y[0]).abs()).sum();
        assert!(difference > 10.0, "order difference {difference}");
        let dry = render(Settings::default(), 440.0, 2000);
        let distorted = render(Settings { distortion_mix: 1.0, ..Settings::default() }, 440.0, 2000);
        let difference: f32 = dry.iter().zip(distorted).map(|(x, y)| (x[0] - y[0]).abs()).sum();
        assert!(difference > 10.0);
    }

    #[test]
    fn live_order_changes_fade_to_dry_and_coalesce() {
        let settings = Settings { distortion_mix: 1.0, eq_mix: 1.0, eq_low: 12.0, ..Settings::default() };
        let mut first = Kind::ALL;
        first.swap(0, 5);
        let mut latest = Kind::ALL;
        latest.swap(0, 6);
        let first = order_index(first) as u16;
        let latest = order_index(latest) as u16;
        let mut fx = Effects::new(8000.0, settings);
        fx.set(Settings { order: first, ..settings });
        for _ in 0..24 {
            fx.process([0.2, -0.2]);
        }
        assert_eq!(fx.order_index, 0);
        assert!(fx.order_fade > 0.0 && fx.order_fade < 1.0);
        fx.set(Settings { order: latest, ..settings });
        for _ in 0..200 {
            let output = fx.process([0.2, -0.2]);
            assert_ne!(fx.order_index, first);
            if fx.order_index == latest {
                assert_eq!(fx.order_fade, 0.0);
                assert_eq!(output, [0.2, -0.2]);
                break;
            }
        }
        assert_eq!(fx.order_index, latest);
        for _ in 0..200 {
            fx.process([0.2, -0.2]);
        }
        assert_eq!(fx.order_fade, 1.0);
    }

    #[test]
    fn returning_to_current_order_reverses_the_fade() {
        let settings = Settings { distortion_mix: 1.0, ..Settings::default() };
        let mut fx = Effects::new(8000.0, settings);
        fx.set(Settings { order: 1, ..settings });
        for _ in 0..24 {
            fx.process([0.1; 2]);
        }
        fx.set(settings);
        for _ in 0..200 {
            fx.process([0.1; 2]);
            assert_eq!(fx.order_index, 0);
        }
        assert_eq!(fx.order_fade, 1.0);
    }

    #[test]
    fn live_reordering_keeps_delay_history() {
        let settings = Settings { delay_mix: 1.0, delay_time: 0.05, delay_feedback: 0.0, ..Settings::default() };
        let mut fx = Effects::new(8000.0, settings);
        fx.process([1.0, 0.0]);
        let mut reversed = Kind::ALL;
        reversed.reverse();
        fx.set(Settings { order: order_index(reversed) as u16, ..settings });
        for _ in 1..400 {
            fx.process([0.0; 2]);
        }
        let echo = fx.process([0.0; 2]);
        assert!((echo[0] - 1.0).abs() < 1e-5 && echo[1].abs() < 1e-5, "{echo:?}");
    }

    #[test]
    fn phaser_changes_with_depth_rate_and_feedback() {
        let settings = Settings { phaser_mix: 0.5, phaser_depth: 1.0, ..Settings::default() };
        let a = render(settings, 440.0, 8000);
        let b = render(Settings { phaser_rate: 3.0, phaser_feedback: -0.5, ..settings }, 440.0, 8000);
        let difference: f32 = a.iter().zip(b).map(|(x, y)| (x[0] - y[0]).abs() + (x[0] - x[1]).abs()).sum();
        assert!(difference > 100.0, "phaser difference {difference}");
    }

    #[test]
    fn reverb_has_a_stereo_tail_and_reset_invalidates_it() {
        let settings = Settings { reverb_mix: 1.0, reverb_size: 0.8, ..Settings::default() };
        let mut fx = Effects::new(8000.0, settings);
        let mut peak = [0.0_f32; 2];
        let mut stereo = 0.0;
        for i in 0..8000 {
            let frame = fx.process(if i == 0 { [1.0, 0.0] } else { [0.0; 2] });
            for ch in 0..2 {
                peak[ch] = peak[ch].max(frame[ch].abs());
            }
            stereo += (frame[0] - frame[1]).abs();
            if i == 1 {
                assert!(fx.active());
            }
        }
        assert!(peak[0] > 0.05 && peak[1] > 0.05 && stereo > 0.5, "{peak:?}, {stereo}");
        fx.reset(settings);
        for _ in 0..1000 {
            assert_eq!(fx.process([0.0; 2]), [0.0; 2]);
        }
        assert!(!fx.active());
    }

    #[test]
    fn eq_bands_and_compression_are_effective() {
        let settings = Settings { eq_mix: 1.0, eq_low: 12.0, eq_mid: 0.0, eq_high: -12.0, ..Settings::default() };
        let low = render(settings, 60.0, 4000);
        let high = render(settings, 3500.0, 4000);
        let dry = render(Settings::default(), 440.0, 4000);
        assert!(rms(&low[1000..]) > rms(&dry[1000..]) * 2.0);
        assert!(rms(&high[1000..]) < rms(&dry[1000..]) * 0.7);
        let compressed = render(
            Settings {
                compressor_mix: 1.0,
                compressor_threshold: -24.0,
                compressor_ratio: 10.0,
                compressor_attack: 0.001,
                ..Settings::default()
            },
            440.0,
            4000,
        );
        assert!(rms(&compressed[1000..]) < rms(&dry[1000..]) * 0.5);
    }

    #[test]
    fn invalid_automation_values_remain_finite() {
        let settings = Settings {
            order: u16::MAX,
            distortion_mix: 2.0,
            distortion_drive: f32::INFINITY,
            chorus_mix: f32::NAN,
            chorus_rate: f32::NEG_INFINITY,
            phaser_mix: 1.0,
            phaser_feedback: 100.0,
            delay_mix: 1.0,
            delay_time: f32::NAN,
            delay_feedback: 100.0,
            reverb_mix: 1.0,
            reverb_size: 100.0,
            reverb_damping: f32::NAN,
            eq_mix: 1.0,
            eq_low: f32::NAN,
            eq_high: 100.0,
            compressor_mix: 1.0,
            compressor_threshold: f32::NAN,
            compressor_ratio: 100.0,
            compressor_attack: 0.0,
            compressor_release: f32::INFINITY,
            ..Settings::default()
        };
        for rate in [f64::NAN, 8000.0, 384000.0] {
            let mut fx = Effects::new(rate, Settings::default());
            fx.set(settings);
            for _ in 0..1000 {
                assert!(fx.process([0.1, -0.1]).iter().all(|sample| sample.is_finite()));
            }
        }
    }
}
