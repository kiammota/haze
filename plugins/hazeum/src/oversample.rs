// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Oversampled synthesis with fixed host latency and live, crossfaded changes.

use dsp::oversample::{HalfBand, HalfBandKernel};
use dsp::wavetable::Wavetable;

use crate::synth::{Note, Settings, Synth, VoiceMode};

// A downsampler contributes 32 samples at its input rate. Two stages
// therefore contribute 32/4 + 32/2 host samples.
pub const LATENCY: usize = 24;
const BLOCK: usize = 64;
const FADE: usize = 128;
const TAIL: usize = 128;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(usize)]
pub enum Factor {
    #[default]
    X1,
    X2,
    X4,
}

impl Factor {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::X2,
            2 => Self::X4,
            _ => Self::X1,
        }
    }

    fn ratio(self) -> usize {
        1 << self as usize
    }
}

struct Path {
    synth: Synth,
    factor: Factor,
    stages: [[HalfBand; 2]; 2],
    delay: [[f32; LATENCY]; 2],
    delay_pos: usize,
    tail: usize,
}

impl Path {
    fn new(factor: Factor, synth: Synth) -> Self {
        Self { synth, factor, stages: [[HalfBand::default(); 2]; 2], delay: [[0.0; LATENCY]; 2], delay_pos: 0, tail: 0 }
    }

    fn render(
        &mut self,
        kernel: &HalfBandKernel,
        table: &Wavetable,
        settings: Settings,
        rate: f64,
        output: (&mut [f32], &mut [f32]),
        ended: impl FnMut(Note),
    ) {
        let (left, right) = output;
        let n = left.len();
        debug_assert!(n <= BLOCK && right.len() == n);
        let ratio = self.factor.ratio();
        let mut l = [0.0; BLOCK * 4];
        let mut r = [0.0; BLOCK * 4];
        let was_active = self.synth.active();
        // Preserve the in-band level of white noise after decimation.
        let settings = Settings { noise: settings.noise * (ratio as f32).sqrt(), ..settings };
        self.synth.render(table, settings, rate * ratio as f64, &mut l[..n * ratio], &mut r[..n * ratio], ended);
        self.tail = if was_active || self.synth.active() { TAIL } else { self.tail.saturating_sub(n) };
        let padding = match self.factor {
            Factor::X1 => LATENCY,
            Factor::X2 => LATENCY - 16,
            Factor::X4 => 0,
        };
        for i in 0..n {
            for (ch, (input, output)) in [(&l[..], &mut *left), (&r[..], &mut *right)].into_iter().enumerate() {
                let mut y = match self.factor {
                    Factor::X1 => input[i],
                    Factor::X2 => self.stages[ch][0].down(kernel, [input[2 * i], input[2 * i + 1]]),
                    Factor::X4 => {
                        let a = self.stages[ch][1].down(kernel, [input[4 * i], input[4 * i + 1]]);
                        let b = self.stages[ch][1].down(kernel, [input[4 * i + 2], input[4 * i + 3]]);
                        self.stages[ch][0].down(kernel, [a, b])
                    }
                };
                if padding != 0 {
                    std::mem::swap(&mut y, &mut self.delay[ch][self.delay_pos]);
                }
                output[i] = y;
            }
            if padding != 0 {
                self.delay_pos = (self.delay_pos + 1) % padding;
            }
        }
    }
}

/// All storage is fixed-size. During a factor change, both paths receive
/// identical note events and only the new path reports voice termination.
pub struct Renderer {
    kernel: HalfBandKernel,
    current: Path,
    previous: Option<Path>,
    remaining: usize,
}

impl Renderer {
    pub fn new(factor: Factor) -> Self {
        Self {
            kernel: HalfBandKernel::default(),
            current: Path::new(factor, Synth::default()),
            previous: None,
            remaining: 0,
        }
    }

    pub fn reset(&mut self, factor: Factor) {
        self.current = Path::new(factor, Synth::default());
        self.previous = None;
        self.remaining = 0;
    }

    pub fn set_factor(&mut self, factor: Factor) {
        if self.current.factor == factor || self.previous.is_some() {
            return;
        }
        let next = Path::new(factor, self.current.synth.clone());
        self.previous = Some(std::mem::replace(&mut self.current, next));
        // The new path must first fill its fixed-latency output.
        self.remaining = LATENCY + FADE;
    }

    pub fn set_mode(&mut self, mode: VoiceMode, mut ended: impl FnMut(Note)) {
        if let Some(old) = &mut self.previous {
            old.synth.set_mode(mode, |_| {});
        }
        self.current.synth.set_mode(mode, &mut ended);
    }

    pub fn note_on(&mut self, note: Note, velocity: f32, settings: Settings, mut ended: impl FnMut(Note)) {
        if let Some(old) = &mut self.previous {
            old.synth.note_on(note, velocity, settings, |_| {});
        }
        self.current.synth.note_on(note, velocity, settings, &mut ended);
    }

    pub fn note_off(&mut self, note: Note, choke: bool, settings: Settings, mut ended: impl FnMut(Note)) {
        if let Some(old) = &mut self.previous {
            old.synth.note_off(note, choke, settings, |_| {});
        }
        self.current.synth.note_off(note, choke, settings, &mut ended);
    }

    pub fn all_off(&mut self, channel: u8, choke: bool, settings: Settings, mut ended: impl FnMut(Note)) {
        if let Some(old) = &mut self.previous {
            old.synth.all_off(channel, choke, settings, |_| {});
        }
        self.current.synth.all_off(channel, choke, settings, &mut ended);
    }

    pub fn bend(&mut self, bend: f64) {
        self.current.synth.bend = bend;
        if let Some(old) = &mut self.previous {
            old.synth.bend = bend;
        }
    }

    pub fn active(&self) -> bool {
        self.current.synth.active() || self.current.tail != 0 || self.previous.is_some()
    }

    pub fn render(
        &mut self,
        table: &Wavetable,
        settings: Settings,
        rate: f64,
        left: &mut [f32],
        right: &mut [f32],
        mut ended: impl FnMut(Note),
    ) {
        debug_assert_eq!(left.len(), right.len());
        for (left, right) in left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)) {
            let n = left.len();
            self.current.render(&self.kernel, table, settings, rate, (left, right), &mut ended);
            if let Some(old) = &mut self.previous {
                let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
                old.render(&self.kernel, table, settings, rate, (&mut l[..n], &mut r[..n]), |_| {});
                for i in 0..n {
                    let weight = (FADE.saturating_sub(self.remaining.saturating_sub(LATENCY))) as f32 / FADE as f32;
                    left[i] = l[i] + (left[i] - l[i]) * weight;
                    right[i] = r[i] + (right[i] - r[i]) * weight;
                    self.remaining = self.remaining.saturating_sub(1);
                }
                if self.remaining == 0 {
                    self.previous = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{modulation, params::WaveParams, synth::factory_table};

    const RATE: f64 = 48000.0;

    fn settings() -> Settings {
        Settings { attack: 0.001, decay: 0.001, sustain: 1.0, release: 0.01, ..WaveParams::default().settings() }
    }

    fn note(key: u8) -> Note {
        Note { channel: 0, key, id: Some(i32::from(key)) }
    }

    fn tone(factor: Factor, key: u8, settings: Settings) -> Vec<f32> {
        let table = factory_table();
        let mut renderer = Renderer::new(factor);
        renderer.note_on(note(key), 1.0, settings, |_| {});
        let (mut left, mut right) = (vec![0.0; 8192], vec![0.0; 8192]);
        renderer.render(&table, settings, RATE, &mut left, &mut right, |_| {});
        assert!(left.iter().zip(right).all(|(l, r)| (l - r).abs() < 1e-6));
        left
    }

    #[test]
    fn factors_preserve_pitch_level_and_phase_at_the_same_latency() {
        let reference = tone(Factor::X1, 69, settings());
        for factor in [Factor::X2, Factor::X4] {
            let other = tone(factor, 69, settings());
            let error =
                reference[512..].iter().zip(&other[512..]).map(|(a, b)| f64::from(a - b).powi(2)).sum::<f64>().sqrt();
            let energy = reference[512..].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>().sqrt();
            assert!(error < energy * 0.005, "{factor:?}: relative error {}", error / energy);
        }
    }

    #[test]
    fn oversampling_removes_folded_ring_modulation_sidebands() {
        let s = Settings {
            modulation: modulation::Settings {
                mode: modulation::Mode::Ring,
                ratio: 8.0,
                depth: 1.0,
                ..Default::default()
            },
            ..settings()
        };
        let rms = |v: &[f32]| (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        let plain = tone(Factor::X1, 108, s);
        let high = tone(Factor::X4, 108, s);
        let (a, b) = (rms(&plain[1024..]), rms(&high[1024..]));
        assert!(a > 0.01 && b < a * 0.03, "1x {a}, 4x {b}");
    }

    #[test]
    fn changing_factor_preserves_held_notes_and_reports_one_release() {
        let table = factory_table();
        let s = settings();
        let n = note(69);
        let mut renderer = Renderer::new(Factor::X1);
        renderer.note_on(n, 1.0, s, |_| {});
        let (mut left, mut right) = ([0.0; 1024], [0.0; 1024]);
        renderer.render(&table, s, RATE, &mut left[..512], &mut right[..512], |_| {});
        renderer.set_factor(Factor::X4);
        renderer.render(&table, s, RATE, &mut left[512..], &mut right[512..], |_| {});
        assert!(left.iter().all(|x| x.is_finite()));
        let max_step = left[512..].windows(2).map(|p| (p[1] - p[0]).abs()).fold(0.0f32, f32::max);
        assert!(max_step < 0.04, "step {max_step}");
        renderer.set_factor(Factor::X2);
        renderer.note_off(n, false, s, |_| {});
        let (mut l, mut r) = (vec![0.0; 2048], vec![0.0; 2048]);
        let mut ended = Vec::new();
        for (l, r) in l.chunks_mut(7).zip(r.chunks_mut(7)) {
            renderer.render(&table, s, RATE, l, r, |note| ended.push(note));
        }
        assert_eq!(ended, [n]);
        assert!(!renderer.active());
        assert!(l[1500..].iter().all(|v| v.abs() < 1e-7));
    }
}
