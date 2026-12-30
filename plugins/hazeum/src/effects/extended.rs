// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Extended stereo effects rack: Flanger, Bitcrusher, Stereo Enhancer,
//! 3-Band Multiband Compressor, and Post-FX Filter. All state is preallocated.

use std::f32::consts::TAU;

use super::primitives::{audible, db_to_gain, mix, FxSvf, Line};
use super::Settings;

pub const EXT_COUNT: usize = 5;
pub const EXT_ORDER_COUNT: i32 = 120;

// Preserve the existing filter coefficient to keep the sound of saved projects unchanged.
#[expect(
    clippy::approx_constant,
    reason = "The established coefficient is intentionally rounded"
)]
const FILTER_DAMPING: f64 = 1.4142;

/// Stable identifiers for the extended effects rack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ExtKind {
    Flanger,
    Bitcrusher,
    StereoEnhancer,
    MultibandCompressor,
    FxFilter,
}

impl ExtKind {
    pub const ALL: [Self; EXT_COUNT] = [
        Self::Flanger,
        Self::Bitcrusher,
        Self::StereoEnhancer,
        Self::MultibandCompressor,
        Self::FxFilter,
    ];
}

/// Decode a lexicographic permutation rank for the 5 extended effects.
pub fn ext_order_from_index(index: i32) -> [ExtKind; EXT_COUNT] {
    const FACTORIALS: [usize; EXT_COUNT] = [24, 6, 2, 1, 1];
    let mut rank = index.clamp(0, EXT_ORDER_COUNT - 1) as usize;
    let mut available = ExtKind::ALL;
    let mut order = ExtKind::ALL;
    for (i, divisor) in FACTORIALS.into_iter().enumerate() {
        let selected = rank / divisor;
        rank %= divisor;
        order[i] = available[selected];
        available.copy_within(selected + 1..EXT_COUNT - i, selected);
    }
    order
}

/// Encode a permutation of the 5 extended effects.
pub fn ext_order_index(order: [ExtKind; EXT_COUNT]) -> i32 {
    const FACTORIALS: [usize; EXT_COUNT] = [24, 6, 2, 1, 1];
    let mut available = ExtKind::ALL;
    let mut rank = 0;
    for (i, kind) in order.into_iter().enumerate() {
        let Some(selected) = available[..EXT_COUNT - i].iter().position(|c| *c == kind) else {
            return 0;
        };
        rank += selected * FACTORIALS[i];
        available.copy_within(selected + 1..EXT_COUNT - i, selected);
    }
    rank as i32
}

/// Preallocated DSP state for the 5 extended stereo effects.
pub(crate) struct ExtendedRack {
    rate: f32,
    flanger: Line,
    flanger_phase: f32,
    flanger_fb: [f32; 2],
    crusher_hold: [f32; 2],
    crusher_phase: f32,
    haas: Line,
    mono_bass: [FxSvf; 2],
    mb_low: [FxSvf; 2],
    mb_high: [FxSvf; 2],
    mb_env: [f32; 3],
    fx_filter: [FxSvf; 2],
    tails: [usize; EXT_COUNT],
    enabled: [bool; EXT_COUNT],
}

impl ExtendedRack {
    pub(crate) fn new(rate: f32) -> Self {
        Self {
            rate,
            flanger: Line::new((rate * 0.012).ceil() as usize),
            flanger_phase: 0.0,
            flanger_fb: [0.0; 2],
            crusher_hold: [0.0; 2],
            crusher_phase: 0.0,
            haas: Line::new((rate * 0.025).ceil() as usize),
            mono_bass: [FxSvf::default(); 2],
            mb_low: [FxSvf::default(); 2],
            mb_high: [FxSvf::default(); 2],
            mb_env: [0.0; 3],
            fx_filter: [FxSvf::default(); 2],
            tails: [0; EXT_COUNT],
            enabled: [false; EXT_COUNT],
        }
    }

    pub(crate) fn clear_kind(&mut self, kind: ExtKind) {
        self.tails[kind as usize] = 0;
        self.enabled[kind as usize] = false;
        match kind {
            ExtKind::Flanger => {
                self.flanger.clear();
                self.flanger_phase = 0.0;
                self.flanger_fb = [0.0; 2];
            }
            ExtKind::Bitcrusher => {
                self.crusher_hold = [0.0; 2];
                self.crusher_phase = 0.0;
            }
            ExtKind::StereoEnhancer => {
                self.haas.clear();
                self.mono_bass.iter_mut().for_each(FxSvf::clear);
            }
            ExtKind::MultibandCompressor => {
                self.mb_low.iter_mut().for_each(FxSvf::clear);
                self.mb_high.iter_mut().for_each(FxSvf::clear);
                self.mb_env = [0.0; 3];
            }
            ExtKind::FxFilter => {
                self.fx_filter.iter_mut().for_each(FxSvf::clear);
            }
        }
    }

    pub(crate) fn reset(&mut self) {
        for kind in ExtKind::ALL {
            self.clear_kind(kind);
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.tails.iter().any(|t| *t != 0)
    }

    fn touch(&mut self, kind: ExtKind, input: [f32; 2], wet: [f32; 2], length: usize) {
        let tail = &mut self.tails[kind as usize];
        *tail = tail.saturating_sub(1);
        if audible(input) || audible(wet) {
            *tail = (*tail).max(length);
        }
    }

    pub(crate) fn process(
        &mut self,
        mut input: [f32; 2],
        s: Settings,
        order: [ExtKind; EXT_COUNT],
    ) -> [f32; 2] {
        for kind in order {
            let amount = match kind {
                ExtKind::Flanger => s.flanger_mix,
                ExtKind::Bitcrusher => s.crusher_mix,
                ExtKind::StereoEnhancer => s.stereo_mix,
                ExtKind::MultibandCompressor => s.mbcomp_mix,
                ExtKind::FxFilter => s.fx_filter_mix,
            };
            if amount == 0.0 {
                if self.enabled[kind as usize] {
                    self.clear_kind(kind);
                }
                continue;
            }
            self.enabled[kind as usize] = true;
            input = match kind {
                ExtKind::Flanger => self.flanger(input, s),
                ExtKind::Bitcrusher => self.bitcrusher(input, s),
                ExtKind::StereoEnhancer => self.stereo_enhancer(input, s),
                ExtKind::MultibandCompressor => self.multiband(input, s),
                ExtKind::FxFilter => self.fx_filter(input, s),
            };
        }
        input
    }

    fn flanger(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let lfo_l = 0.5 + 0.5 * (self.flanger_phase * TAU).sin();
        let lfo_r = 0.5 + 0.5 * ((self.flanger_phase + 0.25) * TAU).sin();
        self.flanger_phase = (self.flanger_phase + s.flanger_rate / self.rate).fract();
        let d_l = (0.0007 + 0.0055 * s.flanger_depth * lfo_l) * self.rate;
        let d_r = (0.0007 + 0.0055 * s.flanger_depth * lfo_r) * self.rate;
        let wet = [self.flanger.read(0, d_l), self.flanger.read(1, d_r)];
        let push = [
            (input[0] + s.flanger_feedback * wet[0]).tanh(),
            (input[1] + s.flanger_feedback * wet[1]).tanh(),
        ];
        self.flanger.push(push);
        self.flanger_fb = wet;
        self.touch(
            ExtKind::Flanger,
            input,
            wet,
            (self.rate * 0.025).ceil() as usize,
        );
        mix(
            input,
            [0.5 * (input[0] + wet[0]), 0.5 * (input[1] + wet[1])],
            s.flanger_mix,
        )
    }

    fn bitcrusher(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let step = 1.0 / s.crusher_downsample.max(1.0);
        self.crusher_phase += step;
        if self.crusher_phase >= 1.0 {
            self.crusher_phase -= self.crusher_phase.floor();
            let levels = 2.0_f32.powf(s.crusher_bits.clamp(2.0, 16.0) - 1.0);
            let drive = s.crusher_drive.clamp(1.0, 12.0);
            for ch in 0..2 {
                let driven = (input[ch] * drive).tanh();
                self.crusher_hold[ch] = (driven * levels).round() / levels;
            }
        }
        mix(input, self.crusher_hold, s.crusher_mix)
    }

    fn stereo_enhancer(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        // Optional Haas micro-delay on right channel for perceived width.
        let haas_samples = (s.stereo_haas * 0.001 * self.rate).max(0.0);
        self.haas.push(input);
        let right = if haas_samples >= 1.0 {
            self.haas.read(1, haas_samples)
        } else {
            input[1]
        };
        let sig = [input[0], right];

        // Split low end (< 150 Hz) so mono-bass keeps sub frequencies centered.
        let g = (std::f64::consts::PI * 150.0 / f64::from(self.rate)).tan();
        let (low_l, _, high_l) = self.mono_bass[0].step(f64::from(sig[0]), g, FILTER_DAMPING);
        let (low_r, _, high_r) = self.mono_bass[1].step(f64::from(sig[1]), g, FILTER_DAMPING);

        let low_mid = 0.5 * (low_l + low_r);
        let low_side = 0.5 * (low_l - low_r) * (1.0 - f64::from(s.stereo_mono_bass));
        let high_mid = 0.5 * (high_l + high_r);
        let high_side = 0.5 * (high_l - high_r) * f64::from(s.stereo_width);

        let wet = [
            ((low_mid + low_side) + (high_mid + high_side)) as f32,
            ((low_mid - low_side) + (high_mid - high_side)) as f32,
        ];
        self.touch(
            ExtKind::StereoEnhancer,
            input,
            wet,
            (self.rate * 0.025).ceil() as usize,
        );
        mix(input, wet, s.stereo_mix)
    }

    fn multiband(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        // 3-band crossover at 200 Hz and 2500 Hz with per-band OTT-style dynamics.
        let rate = f64::from(self.rate);
        let g_lo = (std::f64::consts::PI * 200.0 / rate).tan();
        let g_hi = (std::f64::consts::PI * 2500.0 / rate).tan();

        let mut bands = [[0.0_f32; 2]; 3];
        for ch in 0..2 {
            let (lo, _, rest) = self.mb_low[ch].step(f64::from(input[ch]), g_lo, FILTER_DAMPING);
            let (mid, _, hi) = self.mb_high[ch].step(rest, g_hi, FILTER_DAMPING);
            bands[0][ch] = lo as f32;
            bands[1][ch] = mid as f32;
            bands[2][ch] = hi as f32;
        }

        let atk = 1.0 - (-1.0 / (0.008 * self.rate)).exp();
        let rel = 1.0 - (-1.0 / (0.12 * self.rate)).exp();
        let gains = [
            db_to_gain(s.mbcomp_low),
            db_to_gain(s.mbcomp_mid),
            db_to_gain(s.mbcomp_high),
        ];
        let hi_thresh = 0.20_f32;
        let lo_thresh = 0.09_f32;
        let noise_gate = 1.5e-4_f32;
        let ratio = 1.0 + 7.0 * s.mbcomp_amount;

        let mut wet = [0.0_f32; 2];
        for b in 0..3 {
            let peak = bands[b][0].abs().max(bands[b][1].abs());
            let c = if peak > self.mb_env[b] { atk } else { rel };
            self.mb_env[b] += c * (peak - self.mb_env[b]);
            let env = self.mb_env[b].max(1e-5);
            let dyn_gain = if env > hi_thresh {
                // Downward compression above upper threshold.
                (env / hi_thresh).powf(ratio.recip() - 1.0)
            } else if env < lo_thresh && env > noise_gate {
                // OTT-style upward lift below lower threshold, gated above silence.
                let gate_fade = ((env - noise_gate) / (noise_gate * 4.0)).clamp(0.0, 1.0);
                let lift = (lo_thresh / env).powf(0.32 * s.mbcomp_amount).min(3.0);
                1.0 + (lift - 1.0) * gate_fade
            } else {
                1.0
            };
            let g = dyn_gain * gains[b];
            wet[0] += bands[b][0] * g;
            wet[1] += bands[b][1] * g;
        }
        let wet = [wet[0].tanh(), wet[1].tanh()];
        self.touch(
            ExtKind::MultibandCompressor,
            input,
            wet,
            (self.rate * 0.02) as usize,
        );
        mix(input, wet, s.mbcomp_mix)
    }

    fn fx_filter(&mut self, input: [f32; 2], s: Settings) -> [f32; 2] {
        let rate = f64::from(self.rate);
        let cutoff = f64::from(s.fx_filter_cutoff).clamp(20.0, rate * 0.45);
        let q = f64::from(s.fx_filter_resonance).clamp(0.5, 16.0);
        let g = (std::f64::consts::PI * cutoff / rate).tan();
        let k = 1.0 / q;
        let drive = f64::from(s.fx_filter_drive).clamp(1.0, 8.0);
        let norm = (drive).tanh().recip();
        let mut wet = [0.0_f32; 2];
        for ch in 0..2 {
            let driven = (f64::from(input[ch]) * drive).tanh() * norm;
            let (low, band, high) = self.fx_filter[ch].step(driven, g, k);
            let y = match s.fx_filter_mode {
                1 => band,
                2 => high,
                3 => low + high,
                _ => low,
            };
            wet[ch] = if y.is_finite() { y as f32 } else { 0.0 };
        }
        self.touch(ExtKind::FxFilter, input, wet, (self.rate * 0.03) as usize);
        mix(input, wet, s.fx_filter_mix)
    }
}
