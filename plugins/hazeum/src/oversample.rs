// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Oversampled synthesis with fixed host latency and live, crossfaded changes.

use dsp::oversample::{HalfBand, HalfBandKernel};

use crate::synth::{Note, RenderContext, Settings, Synth, VoiceMode};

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
    stages: [[HalfBand; 2]; 4],
    delay: [[f32; LATENCY]; 4],
    delay_pos: usize,
    tail: usize,
}

impl Path {
    fn new(factor: Factor, synth: Synth) -> Self {
        Self {
            synth,
            factor,
            stages: [[HalfBand::default(); 2]; 4],
            delay: [[0.0; LATENCY]; 4],
            delay_pos: 0,
            tail: 0,
        }
    }

    fn reset(&mut self, factor: Factor) {
        self.synth.reset();
        self.factor = factor;
        self.stages = [[HalfBand::default(); 2]; 4];
        self.delay = [[0.0; LATENCY]; 4];
        self.delay_pos = 0;
        self.tail = 0;
    }

    fn copy_from(&mut self, source: &Self, factor: Factor) {
        self.synth.copy_state_from(&source.synth);
        self.factor = factor;
        self.stages = [[HalfBand::default(); 2]; 4];
        self.delay = [[0.0; LATENCY]; 4];
        self.delay_pos = 0;
        self.tail = 0;
    }

    fn render(
        &mut self,
        kernel: &HalfBandKernel,
        context: RenderContext<'_>,
        output: (&mut [f32], &mut [f32]),
        direct: (&mut [f32], &mut [f32]),
        ended: impl FnMut(Note),
    ) {
        let (left, right) = output;
        let (direct_left, direct_right) = direct;
        let n = left.len();
        debug_assert!(n <= BLOCK && right.len() == n);
        let ratio = self.factor.ratio();
        let mut l = [0.0; BLOCK * 4];
        let mut r = [0.0; BLOCK * 4];
        let mut direct_l = [0.0; BLOCK * 4];
        let mut direct_r = [0.0; BLOCK * 4];
        let was_active = self.synth.active();
        // Preserve the in-band level of white noise after decimation.
        let context = RenderContext {
            rate: context.rate * ratio as f64,
            noise_scale: context.noise_scale * (ratio as f32).sqrt(),
            ..context
        };
        self.synth.render_routed(
            context,
            (&mut l[..n * ratio], &mut r[..n * ratio]),
            (&mut direct_l[..n * ratio], &mut direct_r[..n * ratio]),
            ended,
        );
        self.tail = if was_active || self.synth.active() {
            TAIL
        } else {
            self.tail.saturating_sub(n)
        };
        let padding = match self.factor {
            Factor::X1 => LATENCY,
            Factor::X2 => LATENCY - 16,
            Factor::X4 => 0,
        };
        let inputs = [&l[..], &r[..], &direct_l[..], &direct_r[..]];
        let mut outputs = [left, right, direct_left, direct_right];
        for i in 0..n {
            for (ch, (input, output)) in inputs.iter().zip(outputs.iter_mut()).enumerate() {
                let mut y = match self.factor {
                    Factor::X1 => input[i],
                    Factor::X2 => self.stages[ch][0].down(kernel, [input[2 * i], input[2 * i + 1]]),
                    Factor::X4 => {
                        let a = self.stages[ch][1].down(kernel, [input[4 * i], input[4 * i + 1]]);
                        let b =
                            self.stages[ch][1].down(kernel, [input[4 * i + 2], input[4 * i + 3]]);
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

/// Both paths are allocated in advance. A factor change copies fixed-size
/// voice state and crossfades without allocating or destroying a path.
pub struct Renderer {
    kernel: HalfBandKernel,
    paths: [Path; 2],
    current: usize,
    remaining: usize,
}

impl Renderer {
    pub fn new(factor: Factor) -> Self {
        Self {
            kernel: HalfBandKernel::default(),
            paths: std::array::from_fn(|_| Path::new(factor, Synth::default())),
            current: 0,
            remaining: 0,
        }
    }

    pub fn reset(&mut self, factor: Factor) {
        for path in &mut self.paths {
            path.reset(factor);
        }
        self.current = 0;
        self.remaining = 0;
    }

    pub fn set_factor(&mut self, factor: Factor) {
        if self.paths[self.current].factor == factor || self.remaining != 0 {
            return;
        }
        let (first, second) = self.paths.split_at_mut(1);
        if self.current == 0 {
            second[0].copy_from(&first[0], factor);
        } else {
            first[0].copy_from(&second[0], factor);
        }
        self.current = 1 - self.current;
        // The new path must first fill its fixed-latency output.
        self.remaining = LATENCY + FADE;
    }

    fn each_synth(&mut self, mut f: impl FnMut(&mut Synth, bool)) {
        if self.remaining != 0 {
            f(&mut self.paths[1 - self.current].synth, false);
        }
        f(&mut self.paths[self.current].synth, true);
    }

    pub fn set_mode(&mut self, mode: VoiceMode, mut ended: impl FnMut(Note)) {
        self.each_synth(|synth, current| {
            synth.set_mode(mode, |note| {
                if current {
                    ended(note);
                }
            })
        });
    }

    pub fn note_on(
        &mut self,
        note: Note,
        velocity: f32,
        settings: &Settings,
        mut ended: impl FnMut(Note),
    ) {
        self.each_synth(|synth, current| {
            synth.note_on(note, velocity, settings, |note| {
                if current {
                    ended(note);
                }
            })
        });
    }

    pub fn note_off(
        &mut self,
        note: Note,
        choke: bool,
        settings: &Settings,
        mut ended: impl FnMut(Note),
    ) {
        self.each_synth(|synth, current| {
            synth.note_off(note, choke, settings, |note| {
                if current {
                    ended(note);
                }
            })
        });
    }

    pub fn all_off(
        &mut self,
        channel: u8,
        choke: bool,
        settings: &Settings,
        mut ended: impl FnMut(Note),
    ) {
        self.each_synth(|synth, current| {
            synth.all_off(channel, choke, settings, |note| {
                if current {
                    ended(note);
                }
            })
        });
    }

    pub fn bend(&mut self, channel: u8, bend: f64) {
        self.each_synth(|synth, _| synth.bend(channel, bend));
    }

    pub fn wheel(&mut self, channel: u8, value: f32) {
        self.each_synth(|synth, _| synth.wheel(channel, value));
    }

    pub fn aftertouch(&mut self, channel: u8, value: f32) {
        self.each_synth(|synth, _| synth.aftertouch(channel, value));
    }

    pub fn poly_aftertouch(&mut self, channel: u8, key: u8, value: f32) {
        self.each_synth(|synth, _| synth.poly_aftertouch(channel, key, value));
    }

    pub fn sustain(&mut self, channel: u8, down: bool) {
        self.each_synth(|synth, _| synth.sustain(channel, down));
    }

    pub fn active(&self) -> bool {
        self.paths[self.current].synth.active()
            || self.paths[self.current].tail != 0
            || self.remaining != 0
    }

    pub fn active_note_mask(&self) -> u128 {
        self.paths[self.current].synth.active_note_mask()
    }

    /// Render a combined signal for clients without a post-synthesis effects chain.
    pub fn render(
        &mut self,
        context: RenderContext<'_>,
        output: (&mut [f32], &mut [f32]),
        mut ended: impl FnMut(Note),
    ) {
        let (left, right) = output;
        debug_assert_eq!(left.len(), right.len());
        for (left, right) in left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)) {
            let n = left.len();
            let (mut dl, mut dr) = ([0.0; BLOCK], [0.0; BLOCK]);
            self.render_routed(
                context,
                (left, right),
                (&mut dl[..n], &mut dr[..n]),
                &mut ended,
            );
            for i in 0..n {
                left[i] += dl[i];
                right[i] += dr[i];
            }
        }
    }

    /// Render the filtered and direct buses with identical latency and crossfades.
    pub fn render_routed(
        &mut self,
        context: RenderContext<'_>,
        output: (&mut [f32], &mut [f32]),
        direct: (&mut [f32], &mut [f32]),
        mut ended: impl FnMut(Note),
    ) {
        let (left, right) = output;
        let (direct_left, direct_right) = direct;
        debug_assert_eq!(left.len(), right.len());
        debug_assert_eq!(left.len(), direct_left.len());
        debug_assert_eq!(left.len(), direct_right.len());
        for (block_index, (left, right)) in left
            .chunks_mut(BLOCK)
            .zip(right.chunks_mut(BLOCK))
            .enumerate()
        {
            let n = left.len();
            let offset = block_index * BLOCK;
            let dl = &mut direct_left[offset..offset + n];
            let dr = &mut direct_right[offset..offset + n];
            self.paths[self.current].render(
                &self.kernel,
                context,
                (left, right),
                (dl, dr),
                &mut ended,
            );
            if self.remaining != 0 {
                let (mut l, mut r, mut old_dl, mut old_dr) =
                    ([0.0; BLOCK], [0.0; BLOCK], [0.0; BLOCK], [0.0; BLOCK]);
                self.paths[1 - self.current].render(
                    &self.kernel,
                    context,
                    (&mut l[..n], &mut r[..n]),
                    (&mut old_dl[..n], &mut old_dr[..n]),
                    |_| {},
                );
                for i in 0..n {
                    let weight = (FADE.saturating_sub(self.remaining.saturating_sub(LATENCY)))
                        as f32
                        / FADE as f32;
                    left[i] = l[i] + (left[i] - l[i]) * weight;
                    right[i] = r[i] + (right[i] - r[i]) * weight;
                    dl[i] = old_dl[i] + (dl[i] - old_dl[i]) * weight;
                    dr[i] = old_dr[i] + (dr[i] - old_dr[i]) * weight;
                    self.remaining = self.remaining.saturating_sub(1);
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
        let mut settings = WaveParams::default().settings();
        let envelope = &mut settings.matrix.envelopes[0];
        envelope.attack = 0.001;
        envelope.decay = 0.001;
        envelope.sustain = 1.0;
        envelope.release = 0.01;
        settings
    }

    fn context<'a>(
        table: &'a dsp::wavetable::Wavetable,
        settings: &'a Settings,
    ) -> RenderContext<'a> {
        RenderContext {
            spectra: [None; 3],
            sources: None,
            tables: [table; 3],
            settings,
            rate: RATE,
            noise_scale: 1.0,
            tempo_bpm: 120.0,
        }
    }

    fn note(key: u8) -> Note {
        Note {
            channel: 0,
            key,
            id: Some(i32::from(key)),
        }
    }

    fn tone(factor: Factor, key: u8, settings: Settings) -> Vec<f32> {
        let table = factory_table();
        let mut renderer = Renderer::new(factor);
        renderer.note_on(note(key), 1.0, &settings, |_| {});
        let (mut left, mut right) = (vec![0.0; 8192], vec![0.0; 8192]);
        renderer.render(context(&table, &settings), (&mut left, &mut right), |_| {});
        assert!(left.iter().zip(right).all(|(l, r)| (l - r).abs() < 1e-6));
        left
    }

    #[test]
    fn factors_preserve_pitch_level_and_phase_at_the_same_latency() {
        let reference = tone(Factor::X1, 69, settings());
        for factor in [Factor::X2, Factor::X4] {
            let other = tone(factor, 69, settings());
            let error = reference[512..]
                .iter()
                .zip(&other[512..])
                .map(|(a, b)| f64::from(a - b).powi(2))
                .sum::<f64>()
                .sqrt();
            let energy = reference[512..]
                .iter()
                .map(|v| f64::from(*v).powi(2))
                .sum::<f64>()
                .sqrt();
            assert!(
                error < energy * 0.005,
                "{factor:?}: relative error {}",
                error / energy
            );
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
        let rms = |v: &[f32]| {
            (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
        };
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
        renderer.note_on(n, 1.0, &s, |_| {});
        let (mut left, mut right) = ([0.0; 1024], [0.0; 1024]);
        renderer.render(
            context(&table, &s),
            (&mut left[..512], &mut right[..512]),
            |_| {},
        );
        renderer.set_factor(Factor::X4);
        renderer.render(
            context(&table, &s),
            (&mut left[512..], &mut right[512..]),
            |_| {},
        );
        assert!(left.iter().all(|x| x.is_finite()));
        let max_step = left[512..]
            .windows(2)
            .map(|p| (p[1] - p[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(max_step < 0.04, "step {max_step}");
        renderer.set_factor(Factor::X2);
        renderer.note_off(n, false, &s, |_| {});
        let (mut l, mut r) = (vec![0.0; 2048], vec![0.0; 2048]);
        let mut ended = Vec::new();
        for (l, r) in l.chunks_mut(7).zip(r.chunks_mut(7)) {
            renderer.render(context(&table, &s), (l, r), |note| ended.push(note));
        }
        assert_eq!(ended, [n]);
        assert!(!renderer.active());
        assert!(l[1500..].iter().all(|v| v.abs() < 1e-7));
    }
}
