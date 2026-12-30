// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Stereo saturation with fixed-latency, switchable oversampling.

use dsp::oversample::{HalfBand, HalfBandKernel};

pub const LATENCY: usize = 48;
const HISTORY: usize = 192;
const MODES: usize = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(usize)]
pub enum Mode {
    #[default]
    Soft,
    Hard,
    Analog,
    Tape,
    Tube,
    Curve,
}

impl Mode {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Hard,
            2 => Self::Analog,
            3 => Self::Tape,
            4 => Self::Tube,
            5 => Self::Curve,
            _ => Self::Soft,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(usize)]
pub enum Oversampling {
    X1,
    #[default]
    X2,
    X4,
}

impl Oversampling {
    pub fn from_index(i: i32) -> Self {
        match i {
            0 => Self::X1,
            2 => Self::X4,
            _ => Self::X2,
        }
    }
}

pub const IDENTITY: [f32; 9] = [-1.0, -0.75, -0.5, -0.25, 0.0, 0.25, 0.5, 0.75, 1.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    pub oversampling: Oversampling,
    pub drive_db: f32,
    pub mix: f32,
    pub output_db: f32,
    pub auto_gain: bool,
    pub curve: [f32; 9],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Soft,
            oversampling: Oversampling::X2,
            drive_db: 0.0,
            mix: 1.0,
            output_db: 0.0,
            auto_gain: false,
            curve: IDENTITY,
        }
    }
}

fn bounded(v: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        fallback
    }
}

/// The static transfer curve, before drive and output gain. Tape's memory
/// contribution is zero at a steady input.
#[inline]
pub fn transfer(mode: Mode, x: f32, curve: &[f32; 9]) -> f32 {
    let x = bounded(x, -64.0, 64.0, 0.0);
    match mode {
        Mode::Soft | Mode::Tape => x.tanh(),
        Mode::Hard => x.clamp(-1.0, 1.0),
        Mode::Analog => {
            const BIAS: f32 = 0.2;
            let bias = BIAS.tanh();
            ((x + BIAS).tanh() - bias) / (1.0 - bias * bias)
        }
        Mode::Tube => x / (1.0 + x.abs() * if x >= 0.0 { 0.65 } else { 1.35 }),
        Mode::Curve => {
            let p = (x.clamp(-1.0, 1.0) + 1.0) * 4.0;
            let i = (p as usize).min(7);
            let t = p - i as f32;
            let a = bounded(curve[i], -1.0, 1.0, IDENTITY[i]);
            let b = bounded(curve[i + 1], -1.0, 1.0, IDENTITY[i + 1]);
            a + (b - a) * t
        }
    }
}

#[derive(Clone, Copy)]
struct Smooth {
    drive: f32,
    mix: f32,
    output: f32,
    compensation: f32,
    weights: [f32; MODES],
    curve: [f32; 9],
}

impl Smooth {
    fn new(s: Settings) -> Self {
        let drive = 10.0_f32.powf(bounded(s.drive_db, -12.0, 36.0, 0.0) / 20.0);
        let mut weights = [0.0; MODES];
        weights[s.mode as usize] = 1.0;
        Self {
            drive,
            mix: bounded(s.mix, 0.0, 1.0, 1.0),
            output: 10.0_f32.powf(bounded(s.output_db, -24.0, 24.0, 0.0) / 20.0),
            compensation: if s.auto_gain { drive.recip() } else { 1.0 },
            weights,
            curve: std::array::from_fn(|i| bounded(s.curve[i], -1.0, 1.0, IDENTITY[i])),
        }
    }

    fn advance(&mut self, target: Self, k: f32) {
        fn glide(v: &mut f32, t: f32, k: f32) {
            *v = if (t - *v).abs() < 1e-6 {
                t
            } else {
                *v + (t - *v) * k
            };
        }
        glide(&mut self.drive, target.drive, k);
        glide(&mut self.mix, target.mix, k);
        glide(&mut self.output, target.output, k);
        glide(&mut self.compensation, target.compensation, k);
        for (v, t) in self.weights.iter_mut().zip(target.weights) {
            glide(v, t, k);
        }
        for (v, t) in self.curve.iter_mut().zip(target.curve) {
            glide(v, t, k);
        }
    }
}

#[derive(Clone, Copy)]
struct Delay {
    samples: [f32; LATENCY],
    pos: usize,
}

impl Default for Delay {
    fn default() -> Self {
        Self {
            samples: [0.0; LATENCY],
            pos: 0,
        }
    }
}

impl Delay {
    #[inline]
    fn tick(&mut self, x: f32, len: usize) -> f32 {
        if len == 0 {
            return x;
        }
        let y = self.samples[self.pos];
        self.samples[self.pos] = x;
        self.pos = (self.pos + 1) % len;
        y
    }
}

#[derive(Clone, Copy, Default)]
struct Channel {
    stages: [HalfBand; 2],
    delay: Delay,
    tape: f32,
    dc_x: f32,
    dc_y: f32,
}

impl Channel {
    #[inline]
    fn shape(&mut self, x: f32, s: &Smooth, tape_k: f32, dc: f32) -> f32 {
        let x = bounded(x * s.drive, -64.0, 64.0, 0.0);
        self.tape += (x - self.tape) * tape_k;
        let mut y = 0.0;
        for (i, w) in s.weights.iter().copied().enumerate() {
            if w == 0.0 {
                continue;
            }
            let mode = Mode::from_index(i as i32);
            let v = if mode == Mode::Tape {
                (x + 0.18 * (x - self.tape)).tanh()
            } else {
                transfer(mode, x, &s.curve)
            };
            y += w * v;
        }
        // Remove DC generated by asymmetric modes and user curves.
        let out = y - self.dc_x + dc * self.dc_y;
        self.dc_x = y;
        self.dc_y = if out.abs() < 1e-20 { 0.0 } else { out };
        self.dc_y * s.compensation
    }

    #[inline]
    fn process(
        &mut self,
        x: f32,
        factor: Oversampling,
        k: &HalfBandKernel,
        s: &Smooth,
        rates: &Rates,
    ) -> f32 {
        let (y, pad) = match factor {
            Oversampling::X1 => (self.shape(x, s, rates.tape[0], rates.dc[0]), 48),
            Oversampling::X2 => {
                let pair = self.stages[0].up(k, x);
                let pair = pair.map(|v| self.shape(v, s, rates.tape[1], rates.dc[1]));
                (self.stages[0].down(k, pair), 16)
            }
            Oversampling::X4 => {
                let pair = self.stages[0].up(k, x);
                let mut low = [0.0; 2];
                for i in 0..2 {
                    let high = self.stages[1].up(k, pair[i]);
                    let high = high.map(|v| self.shape(v, s, rates.tape[2], rates.dc[2]));
                    low[i] = self.stages[1].down(k, high);
                }
                (self.stages[0].down(k, low), 0)
            }
        };
        self.delay.tick(y, pad)
    }
}

#[derive(Clone, Copy)]
struct Rates {
    tape: [f32; 3],
    dc: [f32; 3],
}

impl Rates {
    fn new(rate: f64) -> Self {
        Self {
            tape: std::array::from_fn(|i| {
                (1.0 - (-std::f64::consts::TAU * 10000.0 / (rate * (1 << i) as f64)).exp()) as f32
            }),
            dc: std::array::from_fn(|i| {
                (-std::f64::consts::TAU * 5.0 / (rate * (1 << i) as f64)).exp() as f32
            }),
        }
    }
}

/// No allocations or locks occur in processing. All factors have the same
/// latency, including the dry path, so factor changes can crossfade live.
pub struct Saturator {
    kernel: HalfBandKernel,
    paths: [[Channel; 2]; 3],
    dry: [Delay; 2],
    last_dry: [f32; 2],
    history: [[f32; 2]; HISTORY],
    pos: usize,
    count: usize,
    settings: Settings,
    current: Smooth,
    target: Smooth,
    weights: [f32; 3],
    rates: Rates,
    smoothing: f32,
}

impl Saturator {
    pub fn new(rate: f64, settings: Settings) -> Self {
        let rate = if rate.is_finite() && rate >= 8000.0 {
            rate
        } else {
            48000.0
        };
        let current = Smooth::new(settings);
        let mut weights = [0.0; 3];
        weights[settings.oversampling as usize] = 1.0;
        Self {
            kernel: HalfBandKernel::default(),
            paths: [[Channel::default(); 2]; 3],
            dry: [Delay::default(); 2],
            last_dry: [0.0; 2],
            history: [[0.0; 2]; HISTORY],
            pos: 0,
            count: 0,
            settings,
            current,
            target: current,
            weights,
            rates: Rates::new(rate),
            smoothing: (1.0 - (-1.0 / (rate * 0.005)).exp()) as f32,
        }
    }

    pub fn set(&mut self, settings: Settings) {
        if self.settings == settings {
            return;
        }
        let index = settings.oversampling as usize;
        if settings.oversampling != self.settings.oversampling && self.weights[index] == 0.0 {
            self.paths[index] = [Channel::default(); 2];
            // Prime the newly selected path from bounded input history.
            for n in 0..self.count {
                let frame = self.history[(self.pos + HISTORY - self.count + n) % HISTORY];
                for (ch, x) in frame.into_iter().enumerate() {
                    self.paths[index][ch].process(
                        x,
                        settings.oversampling,
                        &self.kernel,
                        &self.current,
                        &self.rates,
                    );
                }
            }
        }
        self.settings = settings;
        self.target = Smooth::new(settings);
    }

    #[inline]
    pub fn process_frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        let input = input.map(|v| bounded(v, -64.0, 64.0, 0.0));
        self.current.advance(self.target, self.smoothing);
        let mut wet = [0.0; 2];
        for (i, factor) in [Oversampling::X1, Oversampling::X2, Oversampling::X4]
            .into_iter()
            .enumerate()
        {
            let target = f32::from(i == self.settings.oversampling as usize);
            let w = &mut self.weights[i];
            *w = if (target - *w).abs() < 1e-5 {
                target
            } else {
                *w + (target - *w) * self.smoothing
            };
            if *w == 0.0 {
                continue;
            }
            for ch in 0..2 {
                wet[ch] += *w
                    * self.paths[i][ch].process(
                        input[ch],
                        factor,
                        &self.kernel,
                        &self.current,
                        &self.rates,
                    );
            }
        }
        self.history[self.pos] = input;
        self.pos = (self.pos + 1) % HISTORY;
        self.count = (self.count + 1).min(HISTORY);
        self.last_dry = std::array::from_fn(|ch| self.dry[ch].tick(input[ch], LATENCY));
        std::array::from_fn(|ch| {
            let dry = self.last_dry[ch];
            (dry + (wet[ch] - dry) * self.current.mix) * self.current.output
        })
    }

    /// Input aligned to the most recent output, for metering and comparison.
    pub fn aligned_input(&self) -> [f32; 2] {
        self.last_dry
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn transfer_modes_and_custom_curve_are_distinct_and_bounded() {
        let mut curve = IDENTITY;
        curve[6] = 0.1;
        assert!((transfer(Mode::Curve, 0.5, &IDENTITY) - 0.5).abs() < 1e-6);
        assert!((transfer(Mode::Curve, 0.5, &curve) - 0.1).abs() < 1e-6);
        assert_eq!(transfer(Mode::Hard, 4.0, &curve), 1.0);
        assert!(transfer(Mode::Soft, 1.0, &curve) < 0.8);
        assert!(
            (transfer(Mode::Tube, 0.5, &curve) + transfer(Mode::Tube, -0.5, &curve)).abs() > 0.05
        );
        for mode in [
            Mode::Soft,
            Mode::Hard,
            Mode::Analog,
            Mode::Tape,
            Mode::Tube,
            Mode::Curve,
        ] {
            assert_eq!(transfer(mode, 0.0, &curve), 0.0);
            assert!(transfer(mode, f32::NAN, &curve).is_finite());
        }
    }

    #[test]
    fn dry_is_exactly_delayed_and_channels_are_independent() {
        for factor in [Oversampling::X1, Oversampling::X2, Oversampling::X4] {
            let mut sat = Saturator::new(
                48000.0,
                Settings {
                    oversampling: factor,
                    mix: 0.0,
                    ..Default::default()
                },
            );
            let y: Vec<_> = (0..100)
                .map(|i| sat.process_frame([if i == 0 { 0.25 } else { 0.0 }, 0.0]))
                .collect();
            assert_eq!(y[LATENCY], [0.25, 0.0]);
            assert!(
                y.iter()
                    .enumerate()
                    .all(|(i, v)| i == LATENCY || *v == [0.0, 0.0])
            );
        }
    }

    fn tone(factor: Oversampling, mode: Mode, drive_db: f32) -> Vec<f32> {
        let mut sat = Saturator::new(
            48000.0,
            Settings {
                oversampling: factor,
                mode,
                drive_db,
                ..Default::default()
            },
        );
        (0..8192)
            .map(|i| {
                let x = (TAU * 819.0 * i as f64 / 4096.0).sin() as f32 * 0.8;
                sat.process_frame([x, 0.0])[0]
            })
            .collect()
    }

    #[test]
    fn oversampling_reduces_folded_harmonics() {
        let amplitude = |x: &[f32], bin: f64| {
            let (re, im) = x.iter().enumerate().fold((0.0, 0.0), |(a, b), (i, &v)| {
                let p = TAU * bin * i as f64 / 4096.0;
                (a + f64::from(v) * p.cos(), b + f64::from(v) * p.sin())
            });
            re.hypot(im) / 4096.0
        };
        let x1 = tone(Oversampling::X1, Mode::Hard, 12.0);
        let x4 = tone(Oversampling::X4, Mode::Hard, 12.0);
        let alias1 = amplitude(&x1[4096..], 1639.0);
        let alias4 = amplitude(&x4[4096..], 1639.0);
        assert!(
            alias1 > 0.02 && alias4 < alias1 * 0.03,
            "{alias1} vs {alias4}"
        );
    }

    #[test]
    fn auto_gain_and_live_factor_changes_remain_finite() {
        let mut s = Settings {
            mode: Mode::Soft,
            oversampling: Oversampling::X1,
            drive_db: 12.0,
            auto_gain: true,
            ..Default::default()
        };
        let mut sat = Saturator::new(48000.0, s);
        let mut power = 0.0f32;
        for i in 0..4000 {
            if i == 1000 {
                s.oversampling = Oversampling::X4;
                sat.set(s);
            }
            if i == 2000 {
                s.oversampling = Oversampling::X2;
                s.mode = Mode::Tube;
                sat.set(s);
            }
            if i == 3000 {
                s.oversampling = Oversampling::X1;
                sat.set(s);
            }
            let x = 0.001 * (TAU * i as f64 / 48.0).sin() as f32;
            let y = sat.process_frame([x, f32::NAN]);
            assert!(y.iter().all(|v| v.is_finite()));
            if (480..960).contains(&i) {
                power += y[0] * y[0];
            }
            assert_eq!(y[1], 0.0);
        }
        let rms = (power / 480.0).sqrt();
        assert!((rms - 0.001 / 2.0_f32.sqrt()).abs() < 2e-6, "{rms}");
    }
}
