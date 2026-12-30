// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Reorderable stereo effects rack (7 core + 5 extended modules).
//! Storage is allocated only during construction. Processing, resetting,
//! and changing settings never allocate or take locks.

use std::f32::consts::TAU;

mod extended;
mod primitives;

pub use extended::{ext_order_from_index, ext_order_index, ExtKind, EXT_COUNT, EXT_ORDER_COUNT};
use extended::ExtendedRack;
use primitives::{allpass_coefficient, audible, db_to_gain, mix, Biquad, Line, ReverbLine};

pub const COUNT: usize = 7;
pub const ORDER_COUNT: i32 = 5040;

/// The stable order of the core effect identifiers in a saved permutation.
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
    pub const ALL: [Self; COUNT] = [
        Self::Distortion,
        Self::Chorus,
        Self::Phaser,
        Self::Delay,
        Self::Reverb,
        Self::Eq,
        Self::Compressor,
    ];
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
        let Some(selected) = available[..COUNT - i]
            .iter()
            .position(|candidate| *candidate == kind)
        else {
            return 0;
        };
        rank += selected * FACTORIALS[i];
        available.copy_within(selected + 1..COUNT - i, selected);
    }
    rank as i32
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Lexicographic rank of the core 7-effect permutation.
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
    // Extended rack (Flanger, Bitcrusher, Stereo Enhancer, Multiband Comp, FX Filter)
    pub ext_order: u8,
    pub ext_pre: bool,
    pub flanger_mix: f32,
    pub flanger_rate: f32,
    pub flanger_depth: f32,
    pub flanger_feedback: f32,
    pub crusher_mix: f32,
    pub crusher_bits: f32,
    pub crusher_downsample: f32,
    pub crusher_drive: f32,
    pub stereo_mix: f32,
    pub stereo_width: f32,
    pub stereo_haas: f32,
    pub stereo_mono_bass: f32,
    pub mbcomp_mix: f32,
    pub mbcomp_amount: f32,
    pub mbcomp_low: f32,
    pub mbcomp_mid: f32,
    pub mbcomp_high: f32,
    pub fx_filter_mix: f32,
    pub fx_filter_mode: i32,
    pub fx_filter_cutoff: f32,
    pub fx_filter_resonance: f32,
    pub fx_filter_drive: f32,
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
            ext_order: 0,
            ext_pre: false,
            flanger_mix: 0.0,
            flanger_rate: 0.35,
            flanger_depth: 0.6,
            flanger_feedback: 0.45,
            crusher_mix: 0.0,
            crusher_bits: 8.0,
            crusher_downsample: 2.0,
            crusher_drive: 1.5,
            stereo_mix: 0.0,
            stereo_width: 1.35,
            stereo_haas: 0.0,
            stereo_mono_bass: 0.85,
            mbcomp_mix: 0.0,
            mbcomp_amount: 0.5,
            mbcomp_low: 0.0,
            mbcomp_mid: 0.0,
            mbcomp_high: 0.0,
            fx_filter_mix: 0.0,
            fx_filter_mode: 0,
            fx_filter_cutoff: 6000.0,
            fx_filter_resonance: 0.8,
            fx_filter_drive: 1.0,
        }
    }
}

impl Settings {
    fn sanitized(self) -> Self {
        let defaults = Self::default();
        let limit = |x: f32, fallback: f32, lo: f32, hi: f32| {
            if x.is_finite() {
                x.clamp(lo, hi)
            } else {
                fallback
            }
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
            compressor_threshold: limit(
                self.compressor_threshold,
                defaults.compressor_threshold,
                -36.0,
                0.0,
            ),
            compressor_ratio: limit(self.compressor_ratio, defaults.compressor_ratio, 1.0, 20.0),
            compressor_attack: limit(
                self.compressor_attack,
                defaults.compressor_attack,
                0.001,
                0.1,
            ),
            compressor_release: limit(
                self.compressor_release,
                defaults.compressor_release,
                0.02,
                1.0,
            ),
            ext_order: self.ext_order.min((EXT_ORDER_COUNT - 1) as u8),
            ext_pre: self.ext_pre,
            flanger_mix: limit(self.flanger_mix, defaults.flanger_mix, 0.0, 1.0),
            flanger_rate: limit(self.flanger_rate, defaults.flanger_rate, 0.05, 8.0),
            flanger_depth: limit(self.flanger_depth, defaults.flanger_depth, 0.0, 1.0),
            flanger_feedback: limit(
                self.flanger_feedback,
                defaults.flanger_feedback,
                -0.85,
                0.85,
            ),
            crusher_mix: limit(self.crusher_mix, defaults.crusher_mix, 0.0, 1.0),
            crusher_bits: limit(self.crusher_bits, defaults.crusher_bits, 2.0, 16.0),
            crusher_downsample: limit(
                self.crusher_downsample,
                defaults.crusher_downsample,
                1.0,
                32.0,
            ),
            crusher_drive: limit(self.crusher_drive, defaults.crusher_drive, 1.0, 12.0),
            stereo_mix: limit(self.stereo_mix, defaults.stereo_mix, 0.0, 1.0),
            stereo_width: limit(self.stereo_width, defaults.stereo_width, 0.0, 2.0),
            stereo_haas: limit(self.stereo_haas, defaults.stereo_haas, 0.0, 20.0),
            stereo_mono_bass: limit(self.stereo_mono_bass, defaults.stereo_mono_bass, 0.0, 1.0),
            mbcomp_mix: limit(self.mbcomp_mix, defaults.mbcomp_mix, 0.0, 1.0),
            mbcomp_amount: limit(self.mbcomp_amount, defaults.mbcomp_amount, 0.0, 1.0),
            mbcomp_low: limit(self.mbcomp_low, defaults.mbcomp_low, -12.0, 12.0),
            mbcomp_mid: limit(self.mbcomp_mid, defaults.mbcomp_mid, -12.0, 12.0),
            mbcomp_high: limit(self.mbcomp_high, defaults.mbcomp_high, -12.0, 12.0),
            fx_filter_mix: limit(self.fx_filter_mix, defaults.fx_filter_mix, 0.0, 1.0),
            fx_filter_mode: self.fx_filter_mode.clamp(0, 3),
            fx_filter_cutoff: limit(
                self.fx_filter_cutoff,
                defaults.fx_filter_cutoff,
                20.0,
                20000.0,
            ),
            fx_filter_resonance: limit(
                self.fx_filter_resonance,
                defaults.fx_filter_resonance,
                0.5,
                16.0,
            ),
            fx_filter_drive: limit(self.fx_filter_drive, defaults.fx_filter_drive, 1.0, 8.0),
        }
    }

    fn all_bypassed(self) -> bool {
        self.distortion_mix == 0.0
            && self.chorus_mix == 0.0
            && self.phaser_mix == 0.0
            && self.delay_mix == 0.0
            && self.reverb_mix == 0.0
            && self.eq_mix == 0.0
            && self.compressor_mix == 0.0
            && self.flanger_mix == 0.0
            && self.crusher_mix == 0.0
            && self.stereo_mix == 0.0
            && self.mbcomp_mix == 0.0
            && self.fx_filter_mix == 0.0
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
    ext_order: [ExtKind; EXT_COUNT],
    ext_order_index: u8,
    target_ext_order: [ExtKind; EXT_COUNT],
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
    extended: ExtendedRack,
}

impl Effects {
    pub fn new(rate: f64, settings: Settings) -> Self {
        let rate = if rate.is_finite() {
            rate.clamp(8000.0, 384000.0) as f32
        } else {
            48000.0
        };
        let settings = settings.sanitized();
        let derived = Derived::new(rate, settings);
        let order = order_from_index(i32::from(settings.order));
        let ext_order = ext_order_from_index(i32::from(settings.ext_order));
        let lengths =
            [0.0297, 0.0371, 0.0411, 0.0533].map(|seconds| (rate * seconds).round() as usize);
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
            ext_order,
            ext_order_index: settings.ext_order,
            target_ext_order: ext_order,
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
            phaser_range: [
                allpass_coefficient(rate, 180.0),
                allpass_coefficient(rate, 3000.0),
            ],
            eq_state: [[[0.0; 2]; 3]; 2],
            envelope: 0.0,
            tails: [0; COUNT],
            enabled: [false; COUNT],
            extended: ExtendedRack::new(rate),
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
        self.ext_order = ext_order_from_index(i32::from(settings.ext_order));
        self.ext_order_index = settings.ext_order;
        self.target_ext_order = self.ext_order;
        self.order_fade = 1.0;
        for kind in Kind::ALL {
            self.clear_kind(kind);
        }
        self.extended.reset();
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
        if settings.ext_order != self.target.ext_order {
            self.target_ext_order = ext_order_from_index(i32::from(settings.ext_order));
        }
        self.target_derived = Derived::new(self.rate, settings);
        self.target = settings;
    }

    pub fn active(&self) -> bool {
        self.tails.iter().any(|tail| *tail != 0) || self.extended.active()
    }

    fn advance_order(&mut self) -> f32 {
        let order_changed =
            self.order_index != self.target.order || self.ext_order_index != self.target.ext_order;
        if order_changed {
            self.order_fade = (self.order_fade - self.order_fade_step).max(0.0);
            if self.order_fade == 0.0 {
                self.order = self.target_order;
                self.order_index = self.target.order;
                self.ext_order = self.target_ext_order;
                self.ext_order_index = self.target.ext_order;
            }
        } else {
            self.order_fade = (self.order_fade + self.order_fade_step).min(1.0);
        }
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
            compressor_release,
            flanger_mix,
            flanger_rate,
            flanger_depth,
            flanger_feedback,
            crusher_mix,
            crusher_bits,
            crusher_downsample,
            crusher_drive,
            stereo_mix,
            stereo_width,
            stereo_haas,
            stereo_mono_bass,
            mbcomp_mix,
            mbcomp_amount,
            mbcomp_low,
            mbcomp_mid,
            mbcomp_high,
            fx_filter_mix,
            fx_filter_cutoff,
            fx_filter_resonance,
            fx_filter_drive,
        );
        for (current, target) in [
            (&mut s.distortion_mix, t.distortion_mix),
            (&mut s.chorus_mix, t.chorus_mix),
            (&mut s.phaser_mix, t.phaser_mix),
            (&mut s.delay_mix, t.delay_mix),
            (&mut s.reverb_mix, t.reverb_mix),
            (&mut s.eq_mix, t.eq_mix),
            (&mut s.compressor_mix, t.compressor_mix),
            (&mut s.flanger_mix, t.flanger_mix),
            (&mut s.crusher_mix, t.crusher_mix),
            (&mut s.stereo_mix, t.stereo_mix),
            (&mut s.mbcomp_mix, t.mbcomp_mix),
            (&mut s.fx_filter_mix, t.fx_filter_mix),
        ] {
            if target == 0.0 && *current < 1e-5 {
                *current = 0.0;
            }
        }
        s.ping_pong = t.ping_pong;
        s.order = t.order;
        s.ext_order = t.ext_order;
        s.ext_pre = t.ext_pre;
        s.fx_filter_mode = t.fx_filter_mode;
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
        self.touch(
            Kind::Chorus,
            input,
            wet,
            (self.rate * 0.016).ceil() as usize,
        );
        mix(input, wet, s.chorus_mix)
    }

    fn phaser(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let lfo = (self.phaser_phase * TAU).sin();
        self.phaser_phase = (self.phaser_phase + s.phaser_rate / self.rate).fract();
        let mut wet = [0.0; 2];
        for channel in 0..2 {
            let sweep = 0.5 + 0.5 * s.phaser_depth * if channel == 0 { lfo } else { -lfo };
            let coefficient =
                self.phaser_range[0] + sweep * (self.phaser_range[1] - self.phaser_range[0]);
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
        mix(input, wet, s.phaser_mix)
    }

    fn delay(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let samples = s.delay_time * self.rate;
        let wet = [self.delay.read(0, samples), self.delay.read(1, samples)];
        let feedback = if s.ping_pong { [wet[1], wet[0]] } else { wet };
        self.delay.push([
            input[0] + s.delay_feedback * feedback[0],
            input[1] + s.delay_feedback * feedback[1],
        ]);
        self.touch(Kind::Delay, input, wet, samples.ceil() as usize + 2);
        mix(input, wet, s.delay_mix)
    }

    fn reverb(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let delayed = self
            .reverb
            .each_mut()
            .map(|line| line.read(s.reverb_damping));
        let common = delayed.iter().sum::<f32>() * 0.5;
        let injection = [
            (input[0] + input[1]) * 0.35,
            (input[0] - input[1]) * 0.35,
            input[1] * 0.5,
            -input[0] * 0.5,
        ];
        for (i, line) in self.reverb.iter_mut().enumerate() {
            line.push(injection[i] + s.reverb_size * (common - delayed[i]));
        }
        let wet = [
            (delayed[0] + delayed[2]) * 0.7,
            (delayed[1] + delayed[3]) * 0.7,
        ];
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
        let coefficient = if peak > self.envelope {
            self.derived.attack
        } else {
            self.derived.release
        };
        self.envelope += coefficient * (peak - self.envelope);
        let gain = if self.envelope > self.derived.threshold {
            (self.envelope / self.derived.threshold).powf(s.compressor_ratio.recip() - 1.0)
        } else {
            1.0
        };
        mix(input, [input[0] * gain, input[1] * gain], s.compressor_mix)
    }

    fn process_core(&mut self, mut input: [f32; 2], s: Settings) -> [f32; 2] {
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
        input
    }

    /// Process one stereo frame without allocation or synchronization.
    pub fn process(&mut self, mut input: [f32; 2]) -> [f32; 2] {
        if self.current.all_bypassed() && self.target.all_bypassed() {
            self.current = self.target;
            self.derived = self.target_derived;
            self.order = self.target_order;
            self.order_index = self.target.order;
            self.ext_order = self.target_ext_order;
            self.ext_order_index = self.target.ext_order;
            self.order_fade = 1.0;
            return input;
        }
        let order_mix = self.advance_order();
        let dry = input;
        self.smooth();
        let s = self.current;
        if s.ext_pre {
            input = self.extended.process(input, s, self.ext_order);
            input = self.process_core(input, s);
        } else {
            input = self.process_core(input, s);
            input = self.extended.process(input, s, self.ext_order);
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
mod tests;
