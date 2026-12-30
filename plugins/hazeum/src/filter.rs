// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Per-voice stereo topology-preserving state-variable, 24 dB analog-inspired ladder,
//! tuned comb, and 3-band vowel formant filters with smooth source routing.
//! Coefficients are prepared outside the sample loop and smoothed over 5 ms.

/// Source order is oscillator A, B, C, sub, and noise.
pub const SOURCE_COUNT: usize = 5;

/// Number of filter modes, including Bypass.
pub const MODE_COUNT: usize = 13;

/// Human-readable mode labels shared by parameters, HZUM registry, and editor.
pub const MODE_NAMES: &[&str] = &[
    "Bypass",
    "Low pass",
    "Band pass",
    "High pass",
    "Notch",
    "Ladder 24dB",
    "Comb",
    "Formant",
    "Analog LP",
    "Phaser",
    "Flange",
    "All pass",
    "Peak",
];

const COMB_LEN: usize = 128;

// Five classic vowel formant triplets (F1, F2, F3 in Hz) for A, E, I, O, U.
const VOWELS: [[f64; 3]; 5] = [
    [730.0, 1090.0, 2440.0], // A
    [530.0, 1840.0, 2480.0], // E
    [270.0, 2290.0, 3010.0], // I
    [570.0, 840.0, 2410.0],  // O
    [300.0, 870.0, 2240.0],  // U
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum Topology {
    #[default]
    Serial = 0,
    Parallel = 1,
}

impl Topology {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Parallel,
            _ => Self::Serial,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum SourceRoute {
    #[default]
    Filter1 = 0,
    Filter2 = 1,
    Direct = 2,
    Both = 3,
}

impl SourceRoute {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Filter2,
            2 => Self::Direct,
            3 => Self::Both,
            _ => Self::Filter1,
        }
    }

    // Gains for F1, F2 and the dry output. In series, Both follows F1 -> F2.
    fn gains(self, topology: Topology) -> [f32; 3] {
        match self {
            Self::Filter1 => [1.0, 0.0, 0.0],
            Self::Filter2 => [0.0, 1.0, 0.0],
            Self::Direct => [0.0, 0.0, 1.0],
            Self::Both if topology == Topology::Parallel => [0.5, 0.5, 0.0],
            Self::Both => [1.0, 0.0, 0.0],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Routing {
    pub topology: Topology,
    pub sources: [SourceRoute; SOURCE_COUNT],
}

impl Default for Routing {
    fn default() -> Self {
        Self {
            topology: Topology::Serial,
            sources: [SourceRoute::Filter1; SOURCE_COUNT],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilterSettings {
    pub mode: Mode,
    pub cutoff: f32,
    pub resonance: f32,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self {
            mode: Mode::Bypass,
            cutoff: 12000.0,
            resonance: 0.707,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Settings {
    pub filters: [FilterSettings; 2],
    pub routing: Routing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Bypass,
    LowPass,
    BandPass,
    HighPass,
    Notch,
    Ladder,
    Comb,
    Formant,
    AnalogLp,
    Phaser,
    Flange,
    AllPass,
    Peak,
}

impl Mode {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::LowPass,
            2 => Self::BandPass,
            3 => Self::HighPass,
            4 => Self::Notch,
            5 => Self::Ladder,
            6 => Self::Comb,
            7 => Self::Formant,
            8 => Self::AnalogLp,
            9 => Self::Phaser,
            10 => Self::Flange,
            11 => Self::AllPass,
            12 => Self::Peak,
            _ => Self::Bypass,
        }
    }

    fn weights(self) -> [f64; MODE_COUNT] {
        let index = match self {
            Self::Bypass => 0,
            Self::LowPass => 1,
            Self::BandPass => 2,
            Self::HighPass => 3,
            Self::Notch => 4,
            Self::Ladder => 5,
            Self::Comb => 6,
            Self::Formant => 7,
            Self::AnalogLp => 8,
            Self::Phaser => 9,
            Self::Flange => 10,
            Self::AllPass => 11,
            Self::Peak => 12,
        };
        std::array::from_fn(|i| f64::from(i == index))
    }
}

fn vowel_frequencies(cutoff: f64, rate: f64) -> [f64; 3] {
    // Map log cutoff (20..20000 Hz) across the five vowel centers A -> E -> I -> O -> U.
    let norm = ((cutoff.clamp(20.0, 20000.0) / 20.0).ln() / (1000.0_f64).ln()).clamp(0.0, 1.0);
    let pos = norm * (VOWELS.len() - 1) as f64;
    let i = (pos.floor() as usize).min(VOWELS.len() - 2);
    let frac = pos - i as f64;
    let limit = rate * 0.44;
    std::array::from_fn(|band| {
        let f = VOWELS[i][band] + (VOWELS[i + 1][band] - VOWELS[i][band]) * frac;
        f.clamp(80.0, limit)
    })
}

fn svf_coeffs(hz: f64, q: f64, rate: f64) -> [f64; 4] {
    let g = (std::f64::consts::PI * hz.clamp(10.0, rate * 0.45) / rate).tan();
    let k = 1.0 / q.clamp(0.5, 20.0);
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    [a1, a2, g * a2, k]
}

#[derive(Clone, Copy)]
struct State {
    integrator_1: f64,
    integrator_2: f64,
    ladder: [f64; 4],
    comb_buf: [f32; COMB_LEN],
    comb_pos: usize,
    comb_lp: f64,
    formant: [[f64; 2]; 3],
    analog_1: f64,
    analog_2: f64,
    phaser: [f64; 4],
    phaser_fb: f64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            integrator_1: 0.0,
            integrator_2: 0.0,
            ladder: [0.0; 4],
            comb_buf: [0.0; COMB_LEN],
            comb_pos: 0,
            comb_lp: 0.0,
            formant: [[0.0; 2]; 3],
            analog_1: 0.0,
            analog_2: 0.0,
            phaser: [0.0; 4],
            phaser_fb: 0.0,
        }
    }
}

impl State {
    #[inline]
    fn process(&mut self, x: f64, shape: &Shape) -> f64 {
        let w = shape.weights;
        let mut out = x * w[0];

        // Core 2-pole TPT SVF (Bypass / LP / BP / HP / Notch / AllPass / Peak).
        if w[1] + w[2] + w[3] + w[4] + w[11] + w[12] > 0.0 {
            let [a1, a2, a3, k] = shape.coefficients;
            let v3 = x - self.integrator_2;
            let band = a1 * self.integrator_1 + a2 * v3;
            let low = self.integrator_2 + a2 * self.integrator_1 + a3 * v3;
            self.integrator_1 = 2.0 * band - self.integrator_1;
            self.integrator_2 = 2.0 * low - self.integrator_2;
            let high = x - k * band - low;
            let allpass = low - k * band + high;
            let peak = x + shape.peak_gain * band;
            out += low * w[1]
                + band * w[2]
                + high * w[3]
                + (low + high) * w[4]
                + allpass * w[11]
                + peak * w[12];
        }

        // 4-pole 24 dB/oct zero-delay-feedback transistor ladder with soft tanh saturation.
        if w[5] > 0.0 {
            let g = shape.ladder_g;
            let k = shape.ladder_k;
            let big_g = g / (1.0 + g);
            let inv = 1.0 / (1.0 + g);
            let g2 = big_g * big_g;
            let g3 = g2 * big_g;
            let g4 = g2 * g2;
            let s = (g3 * self.ladder[0]
                + g2 * self.ladder[1]
                + big_g * self.ladder[2]
                + self.ladder[3])
                * inv;
            // Soft drive and feedback saturation with unity small-signal gain.
            let sat = |v: f64| (v * 0.5).tanh() * 2.0;
            let u = (sat(x) - k * sat(s)) / (1.0 + k * g4);
            let mut sig = u;
            for stage in &mut self.ladder {
                let v = (sig - *stage) * big_g;
                let y = v + *stage;
                *stage = (y + v).clamp(-6.0, 6.0);
                sig = y;
            }
            // Compensate passband attenuation under high resonance.
            out += sat(sig * (1.0 + 0.5 * k)) * w[5];
        }

        // Tuned damped comb (positive feedback) and jet flange (negative feedback).
        if w[6] + w[10] > 0.0 {
            let delay = shape.comb_delay.clamp(2.0, (COMB_LEN - 2) as f64);
            let whole = delay.floor() as usize;
            let frac = delay - whole as f64;
            let idx0 = (self.comb_pos + COMB_LEN - whole) % COMB_LEN;
            let idx1 = (idx0 + COMB_LEN - 1) % COMB_LEN;
            let delayed = f64::from(self.comb_buf[idx0])
                + (f64::from(self.comb_buf[idx1]) - f64::from(self.comb_buf[idx0])) * frac;
            // Gentle one-pole high-frequency damping in the feedback loop.
            self.comb_lp += 0.35 * (delayed - self.comb_lp);
            let polarity = (w[6] - w[10]) / (w[6] + w[10]).max(1e-9);
            let fb = (x + polarity * shape.comb_fb * self.comb_lp).tanh();
            self.comb_buf[self.comb_pos] = fb as f32;
            self.comb_pos = (self.comb_pos + 1) % COMB_LEN;
            out += fb * (w[6] + w[10]);
        }

        // 3-band parallel vocal formant filter bank (A-E-I-O-U).
        if w[7] > 0.0 {
            let gains = [0.75, 0.55, 0.35];
            let mut sum = 0.0;
            for band in 0..3 {
                let [a1, a2, a3, _k] = shape.formant[band];
                let st = &mut self.formant[band];
                let v3 = x - st[1];
                let bp = a1 * st[0] + a2 * v3;
                let lp = st[1] + a2 * st[0] + a3 * v3;
                st[0] = (2.0 * bp - st[0]).clamp(-8.0, 8.0);
                st[1] = (2.0 * lp - st[1]).clamp(-8.0, 8.0);
                sum += bp * gains[band];
            }
            out += sum.tanh() * w[7];
        }

        // Analog-inspired warm 2-pole low-pass with input saturation and resonance soft-clip.
        if w[8] > 0.0 {
            let [a1, a2, a3, _k] = shape.coefficients;
            let driven = (x * 1.35).tanh();
            let v3 = driven - self.analog_2;
            let band = (a1 * self.analog_1 + a2 * v3).tanh();
            let low = self.analog_2 + a2 * self.analog_1 + a3 * v3;
            self.analog_1 = (2.0 * band - self.analog_1).clamp(-4.0, 4.0);
            self.analog_2 = (2.0 * low - self.analog_2).clamp(-4.0, 4.0);
            out += (low * 0.9).tanh() * w[8];
        }

        // 4-stage cascaded all-pass phaser filter with resonant feedback.
        if w[9] > 0.0 {
            let a = shape.phaser_a;
            let mut s = (x + shape.phaser_fb * self.phaser_fb).tanh();
            for stage in &mut self.phaser {
                let y = -a * s + *stage;
                *stage = (s + a * y).clamp(-4.0, 4.0);
                s = y;
            }
            self.phaser_fb = s;
            out += 0.5 * (x + s) * w[9];
        }

        if out.is_finite() { out } else { 0.0 }
    }
}

#[derive(Clone, Copy, Default)]
struct Shape {
    coefficients: [f64; 4],
    weights: [f64; MODE_COUNT],
    ladder_g: f64,
    ladder_k: f64,
    comb_delay: f64,
    comb_fb: f64,
    formant: [[f64; 4]; 3],
    phaser_a: f64,
    phaser_fb: f64,
    peak_gain: f64,
}

impl Shape {
    fn new(mode: Mode, hz: f32, q: f32, rate: f64) -> Self {
        let rate = if rate.is_finite() && rate >= 8000.0 {
            rate
        } else {
            48000.0
        };
        let hz = if hz.is_finite() {
            f64::from(hz).clamp(10.0, rate * 0.45)
        } else {
            1000.0
        };
        let q = if q.is_finite() {
            f64::from(q).clamp(0.5, 20.0)
        } else {
            0.707
        };
        let coefficients = svf_coeffs(hz, q, rate);
        let ladder_g = (std::f64::consts::PI * hz / rate).tan().clamp(1e-4, 4.0);
        // Map Q (0.5..20.0) smoothly onto ladder feedback k (0.0..3.65, just below runaway).
        let q_norm = ((q - 0.5) / 19.5).clamp(0.0, 1.0);
        let ladder_k = 3.65 * q_norm.powf(0.65);
        let comb_delay = (rate / hz).clamp(2.0, (COMB_LEN - 2) as f64);
        let comb_fb = (0.25 + 0.68 * q_norm.powf(0.55)).clamp(0.0, 0.93);
        let vf = vowel_frequencies(hz, rate);
        let formant_q = (3.0 + q_norm * 10.0).clamp(3.0, 13.0);
        let formant = std::array::from_fn(|b| svf_coeffs(vf[b], formant_q, rate));
        let tan_p = (std::f64::consts::PI * hz / rate).tan();
        let phaser_a = ((1.0 - tan_p) / (1.0 + tan_p)).clamp(-0.98, 0.98);
        let phaser_fb = (0.15 + 0.70 * q_norm.powf(0.6)).clamp(0.0, 0.85);
        let peak_gain = (0.8 + 2.2 * q_norm).clamp(0.8, 3.0);
        Self {
            coefficients,
            weights: mode.weights(),
            ladder_g,
            ladder_k,
            comb_delay,
            comb_fb,
            formant,
            phaser_a,
            phaser_fb,
            peak_gain,
        }
    }
}

/// Steady-state magnitude of the filter used by the voice renderer.
pub fn magnitude(mode: Mode, cutoff: f32, q: f32, rate: f64, frequency: f64) -> f64 {
    let rate = if rate.is_finite() && rate >= 8000.0 {
        rate
    } else {
        48000.0
    };
    let cutoff = if cutoff.is_finite() {
        f64::from(cutoff).clamp(10.0, rate * 0.45)
    } else {
        1000.0
    };
    let q = if q.is_finite() {
        f64::from(q).clamp(0.5, 20.0)
    } else {
        0.707
    };
    if mode == Mode::Bypass {
        return 1.0;
    }
    let freq = frequency.clamp(0.0, rate * 0.499);
    match mode {
        Mode::Bypass => 1.0,
        Mode::LowPass | Mode::BandPass | Mode::HighPass | Mode::Notch | Mode::AnalogLp => {
            let g = (std::f64::consts::PI * cutoff / rate).tan();
            let r = (std::f64::consts::PI * freq / rate).tan() / g;
            let real = 1.0 - r * r;
            let imaginary = r / q;
            let numerator = match mode {
                Mode::LowPass | Mode::AnalogLp => 1.0,
                Mode::BandPass => r,
                Mode::HighPass => r * r,
                Mode::Notch => real.abs(),
                _ => 1.0,
            };
            numerator / real.hypot(imaginary).max(1e-12)
        }
        Mode::Ladder => {
            let g = (std::f64::consts::PI * cutoff / rate).tan();
            let r = (std::f64::consts::PI * freq / rate).tan() / g;
            let q_norm = ((q - 0.5) / 19.5).clamp(0.0, 1.0);
            let k = 3.65 * q_norm.powf(0.65);
            // (1 + j*r)^4 = (1 - 6r^2 + r^4) + j*(4r - 4r^3)
            let real = 1.0 - 6.0 * r * r + r.powi(4) + k;
            let imag = 4.0 * r - 4.0 * r.powi(3);
            (1.0 + 0.35 * k) / real.hypot(imag).max(1e-12)
        }
        Mode::Comb => {
            let delay = (rate / cutoff).clamp(2.0, (COMB_LEN - 2) as f64);
            let q_norm = ((q - 0.5) / 19.5).clamp(0.0, 1.0);
            let fb = (0.25 + 0.68 * q_norm.powf(0.55)).clamp(0.0, 0.93);
            let angle = std::f64::consts::TAU * freq * delay / rate;
            let denom = (1.0 - fb * angle.cos()).hypot(fb * angle.sin()).max(1e-6);
            (1.0 / denom).min(6.0)
        }
        Mode::Formant => {
            let vf = vowel_frequencies(cutoff, rate);
            let q_norm = ((q - 0.5) / 19.5).clamp(0.0, 1.0);
            let fq = (3.0 + q_norm * 10.0).clamp(3.0, 13.0);
            let gains = [0.75, 0.55, 0.35];
            let mut total = 0.0;
            for band in 0..3 {
                let g = (std::f64::consts::PI * vf[band] / rate).tan();
                let r = (std::f64::consts::PI * freq / rate).tan() / g;
                let real = 1.0 - r * r;
                let imag = r / fq;
                total += gains[band] * r / real.hypot(imag).max(1e-12);
            }
            total
        }
        Mode::Phaser => {
            let tan_p = (std::f64::consts::PI * cutoff / rate).tan();
            let a = ((1.0 - tan_p) / (1.0 + tan_p)).clamp(-0.98, 0.98);
            let q_norm = ((q - 0.5) / 19.5).clamp(0.0, 1.0);
            let fb = (0.15 + 0.70 * q_norm.powf(0.6)).clamp(0.0, 0.85);
            let w = std::f64::consts::TAU * freq / rate;
            let (cw, sw) = (w.cos(), w.sin());
            // Single stage H(e^jw) = (-a + e^-jw) / (1 - a*e^-jw)
            let nr = -a + cw;
            let ni = -sw;
            let dr = 1.0 - a * cw;
            let di = a * sw;
            let d2 = (dr * dr + di * di).max(1e-12);
            let hr = (nr * dr + ni * di) / d2;
            let hi = (ni * dr - nr * di) / d2;
            // Raise to 4th power for 4 cascaded all-pass stages.
            let (mut pr, mut pi) = (hr, hi);
            for _ in 0..3 {
                let nr = pr * hr - pi * hi;
                let ni = pr * hi + pi * hr;
                pr = nr;
                pi = ni;
            }
            // Feedback loop: H_fb = P / (1 - fb * P)
            let fdr = 1.0 - fb * pr;
            let fdi = -fb * pi;
            let fd2 = (fdr * fdr + fdi * fdi).max(1e-12);
            let fr = (pr * fdr + pi * fdi) / fd2;
            let fi = (pi * fdr - pr * fdi) / fd2;
            (0.5 * (1.0 + fr).hypot(fi)).min(4.0)
        }
        Mode::Flange => {
            let delay = (rate / cutoff).clamp(2.0, (COMB_LEN - 2) as f64);
            let q_norm = ((q - 0.5) / 19.5).clamp(0.0, 1.0);
            let fb = (0.25 + 0.68 * q_norm.powf(0.55)).clamp(0.0, 0.93);
            let angle = std::f64::consts::TAU * freq * delay / rate;
            let denom = (1.0 + fb * angle.cos()).hypot(fb * angle.sin()).max(1e-6);
            (1.0 / denom).min(6.0)
        }
        Mode::AllPass => 1.0,
        Mode::Peak => {
            let g = (std::f64::consts::PI * cutoff / rate).tan();
            let r = (std::f64::consts::PI * freq / rate).tan() / g;
            let q_norm = ((q - 0.5) / 19.5).clamp(0.0, 1.0);
            let peak_gain = (0.8 + 2.2 * q_norm).clamp(0.8, 3.0);
            let real = 1.0 - r * r;
            let imag = r / q;
            let num_imag = imag + peak_gain * r;
            (real.hypot(num_imag) / real.hypot(imag).max(1e-12)).min(6.0)
        }
    }
}

/// Coefficients shared by all voices for a render segment.
#[derive(Clone, Copy)]
pub struct Prepared {
    shape: Shape,
    smoothing: f64,
}

impl Prepared {
    pub fn new(mode: Mode, hz: f32, q: f32, rate: f64) -> Self {
        let rate = if rate.is_finite() && rate >= 8000.0 {
            rate
        } else {
            48000.0
        };
        Self {
            shape: Shape::new(mode, hz, q, rate),
            smoothing: 1.0 - (-1.0 / (rate * 0.005)).exp(),
        }
    }
}

/// Two independent channels share the same smoothed filter controls.
#[derive(Clone, Copy, Default)]
pub struct Filter {
    channels: [State; 2],
    current: Shape,
    target: Shape,
    smoothing: f64,
    initialized: bool,
}

impl Filter {
    /// Set a prepared target without clearing the filter memory.
    pub fn set(&mut self, prepared: Prepared) {
        self.target = prepared.shape;
        self.smoothing = prepared.smoothing;
        if !self.initialized
            || (self.current.weights == Mode::Bypass.weights() && self.target.weights[0] == 1.0)
        {
            self.current = self.target;
            self.initialized = true;
        }
    }

    #[inline]
    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        if self.current.weights == Mode::Bypass.weights() && self.target.weights[0] == 1.0 {
            return input;
        }
        fn smooth_val(v: &mut f64, t: f64, k: f64) {
            *v = if (t - *v).abs() < 1e-7 {
                t
            } else {
                *v + (t - *v) * k
            };
        }
        fn smooth(current: &mut [f64], target: &[f64], k: f64) {
            for (v, &t) in current.iter_mut().zip(target) {
                smooth_val(v, t, k);
            }
        }
        smooth(
            &mut self.current.coefficients,
            &self.target.coefficients,
            self.smoothing,
        );
        smooth(
            &mut self.current.weights,
            &self.target.weights,
            self.smoothing,
        );
        if self.current.weights[5] > 0.0 || self.target.weights[5] > 0.0 {
            smooth_val(
                &mut self.current.ladder_g,
                self.target.ladder_g,
                self.smoothing,
            );
            smooth_val(
                &mut self.current.ladder_k,
                self.target.ladder_k,
                self.smoothing,
            );
        }
        if self.current.weights[6] + self.current.weights[10] > 0.0
            || self.target.weights[6] + self.target.weights[10] > 0.0
        {
            smooth_val(
                &mut self.current.comb_delay,
                self.target.comb_delay,
                self.smoothing,
            );
            smooth_val(
                &mut self.current.comb_fb,
                self.target.comb_fb,
                self.smoothing,
            );
        }
        if self.current.weights[7] > 0.0 || self.target.weights[7] > 0.0 {
            for b in 0..3 {
                smooth(
                    &mut self.current.formant[b],
                    &self.target.formant[b],
                    self.smoothing,
                );
            }
        }
        if self.current.weights[9] > 0.0 || self.target.weights[9] > 0.0 {
            smooth_val(
                &mut self.current.phaser_a,
                self.target.phaser_a,
                self.smoothing,
            );
            smooth_val(
                &mut self.current.phaser_fb,
                self.target.phaser_fb,
                self.smoothing,
            );
        }
        if self.current.weights[12] > 0.0 || self.target.weights[12] > 0.0 {
            smooth_val(
                &mut self.current.peak_gain,
                self.target.peak_gain,
                self.smoothing,
            );
        }
        if self.current.weights == Mode::Bypass.weights() {
            // A later transition out of bypass must not revive an old tail.
            self.channels = [State::default(); 2];
            return input;
        }
        std::array::from_fn(|ch| {
            self.channels[ch].process(f64::from(input[ch]), &self.current) as f32
        })
    }
}

/// Prepared controls for a two-filter bank. Preparation does not allocate.
#[derive(Clone, Copy)]
pub struct PreparedBank {
    filters: [Prepared; 2],
    routing: Routing,
}

impl PreparedBank {
    pub fn new(settings: Settings, rate: f64) -> Self {
        let filters = settings
            .filters
            .map(|f| Prepared::new(f.mode, f.cutoff, f.resonance, rate));
        Self::from_filters(filters, settings.routing)
    }

    /// Reuse a shared prepared filter when only the other filter is modulated.
    pub fn from_filters(filters: [Prepared; 2], routing: Routing) -> Self {
        Self { filters, routing }
    }
}

/// Per-voice stereo filter state. All storage is fixed-size.
#[derive(Clone, Copy, Default)]
pub struct FilterBank {
    filters: [Filter; 2],
    routing: Routing,
    gains: [[f64; 3]; SOURCE_COUNT],
    target_gains: [[f64; 3]; SOURCE_COUNT],
    serial: f64,
    smoothing: f64,
    initialized: bool,
    moving: bool,
}

impl FilterBank {
    /// Update targets without resetting filter memory or an in-progress ramp.
    pub fn set(&mut self, prepared: PreparedBank) {
        for (filter, target) in self.filters.iter_mut().zip(prepared.filters) {
            filter.set(target);
        }
        self.smoothing = prepared.filters[0].smoothing;
        if !self.initialized || self.routing != prepared.routing {
            self.routing = prepared.routing;
            self.target_gains = self
                .routing
                .sources
                .map(|route| route.gains(self.routing.topology).map(f64::from));
            if self.initialized {
                self.moving = true;
            } else {
                self.gains = self.target_gains;
                self.serial = f64::from(self.routing.topology == Topology::Serial);
                self.initialized = true;
            }
        }
    }

    /// Process stereo sources in A, B, C, sub, noise order.
    /// Serial sends F1 into F2. Sources routed to F2 enter after F1.
    /// Parallel splits Both equally between the filters to preserve dry gain.
    #[inline]
    pub fn process(&mut self, sources: [[f32; 2]; SOURCE_COUNT]) -> [f32; 2] {
        let [filtered, direct] = self.process_buses(sources);
        [filtered[0] + direct[0], filtered[1] + direct[1]]
    }

    /// Return the filter output and the bypass signal separately. Direct
    /// sources must reach the output after the global effects chain.
    #[inline]
    pub fn process_buses(&mut self, sources: [[f32; 2]; SOURCE_COUNT]) -> [[f32; 2]; 2] {
        let mut inputs = [[0.0; 2]; 3];
        if self.moving {
            let mut moving = false;
            let mut smooth = |value: &mut f64, target: f64, k: f64| {
                if (target - *value).abs() < 1e-7 {
                    *value = target;
                } else {
                    *value += (target - *value) * k;
                    moving = true;
                }
            };
            // Smooth every route with the same coefficient, preserving the sum of gains.
            smooth(
                &mut self.serial,
                f64::from(self.routing.topology == Topology::Serial),
                self.smoothing,
            );
            for ((source, gains), target) in
                sources.iter().zip(&mut self.gains).zip(self.target_gains)
            {
                for ((input, gain), target) in inputs.iter_mut().zip(gains).zip(target) {
                    smooth(gain, target, self.smoothing);
                    input[0] += source[0] * *gain as f32;
                    input[1] += source[1] * *gain as f32;
                }
            }
            self.moving = moving;
        } else {
            for (source, route) in sources.iter().zip(self.routing.sources) {
                let gains = route.gains(self.routing.topology);
                for (input, gain) in inputs.iter_mut().zip(gains) {
                    if gain != 0.0 {
                        input[0] += source[0] * gain;
                        input[1] += source[1] * gain;
                    }
                }
            }
        }
        let [first, second, dry] = inputs;
        let first = self.filters[0].process(first);
        let serial = self.serial as f32;
        let second =
            self.filters[1].process([second[0] + first[0] * serial, second[1] + first[1] * serial]);
        [
            [
                first[0] * (1.0 - serial) + second[0],
                first[1] * (1.0 - serial) + second[1],
            ],
            dry,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: [f32; 2], expected: [f32; 2]) {
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 2e-6, "{actual} != {expected}");
        }
    }

    fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
        [a[0] + b[0], a[1] + b[1]]
    }

    fn scaled(a: [f32; 2], scale: f32) -> [f32; 2] {
        [a[0] * scale, a[1] * scale]
    }

    fn bank_settings(topology: Topology) -> Settings {
        Settings {
            filters: [
                FilterSettings {
                    mode: Mode::LowPass,
                    cutoff: 900.0,
                    resonance: 1.2,
                },
                FilterSettings {
                    mode: Mode::HighPass,
                    cutoff: 2400.0,
                    resonance: 0.9,
                },
            ],
            routing: Routing {
                topology,
                sources: [
                    SourceRoute::Filter1,
                    SourceRoute::Filter2,
                    SourceRoute::Direct,
                    SourceRoute::Both,
                    SourceRoute::Direct,
                ],
            },
        }
    }

    #[test]
    fn default_routing_preserves_the_legacy_single_filter() {
        let settings = Settings::default();
        assert_eq!(settings.routing.topology, Topology::Serial);
        assert_eq!(
            settings.routing.sources,
            [SourceRoute::Filter1; SOURCE_COUNT]
        );
        assert_eq!(settings.filters[1].mode, Mode::Bypass);
        let mut bank = FilterBank::default();
        bank.set(PreparedBank::new(settings, 48000.0));
        let sources = [
            [0.2, -0.3],
            [0.1, 0.5],
            [-0.4, 0.2],
            [0.01, 0.02],
            [0.3, -0.1],
        ];
        close(
            bank.process(sources),
            sources.into_iter().fold([0.0; 2], add),
        );
    }

    #[test]
    fn serial_and_parallel_match_independent_stereo_filters() {
        for topology in [Topology::Serial, Topology::Parallel] {
            let settings = bank_settings(topology);
            let mut bank = FilterBank::default();
            bank.set(PreparedBank::new(settings, 48000.0));
            let mut filters = [Filter::default(); 2];
            for (filter, config) in filters.iter_mut().zip(settings.filters) {
                filter.set(Prepared::new(
                    config.mode,
                    config.cutoff,
                    config.resonance,
                    48000.0,
                ));
            }
            for i in 0..8192 {
                let phase = i as f32 * 0.037;
                let sources = [
                    [phase.sin(), (phase * 0.71).cos()],
                    [(phase * 1.31).cos(), 0.3 * (phase * 0.23).sin()],
                    [0.1, -0.2],
                    [0.4 * (phase * 0.43).sin(), 0.2 * (phase * 1.71).cos()],
                    [0.0, 0.0],
                ];
                let expected = match topology {
                    Topology::Serial => {
                        let first = filters[0].process(add(sources[0], sources[3]));
                        add(sources[2], filters[1].process(add(sources[1], first)))
                    }
                    Topology::Parallel => {
                        let half = scaled(sources[3], 0.5);
                        let first = filters[0].process(add(sources[0], half));
                        let second = filters[1].process(add(sources[1], half));
                        add(sources[2], add(first, second))
                    }
                };
                close(bank.process(sources), expected);
            }
        }
    }

    #[test]
    fn routing_automation_preserves_unity_and_repeated_set_does_not_restart_smoothing() {
        for rate in [8000.0, 48000.0, 192000.0, 1536000.0] {
            let mut once = FilterBank::default();
            let mut repeated = FilterBank::default();
            let initial = Settings::default();
            let mut target = initial;
            target.routing = Routing {
                topology: Topology::Parallel,
                sources: [
                    SourceRoute::Both,
                    SourceRoute::Direct,
                    SourceRoute::Filter2,
                    SourceRoute::Both,
                    SourceRoute::Direct,
                ],
            };
            for bank in [&mut once, &mut repeated] {
                bank.set(PreparedBank::new(initial, rate));
                bank.set(PreparedBank::new(target, rate));
            }
            let sources = [
                [0.25, -0.1],
                [0.1, 0.2],
                [-0.3, 0.1],
                [0.2, -0.1],
                [-0.1, 0.3],
            ];
            let expected = sources.into_iter().fold([0.0; 2], add);
            for _ in 0..16384 {
                repeated.set(PreparedBank::new(target, rate));
                let actual = once.process(sources);
                close(actual, expected);
                close(repeated.process(sources), actual);
            }
        }
    }

    #[test]
    fn bypass_does_not_reintroduce_an_old_filter_tail() {
        let mut filter = Filter::default();
        let low = Prepared::new(Mode::LowPass, 30.0, 20.0, 48000.0);
        filter.set(low);
        filter.process([1.0, -1.0]);
        filter.set(Prepared::new(Mode::Bypass, 30.0, 20.0, 48000.0));
        for _ in 0..10000 {
            filter.process([0.0; 2]);
        }
        filter.set(low);
        for _ in 0..1000 {
            assert_eq!(filter.process([0.0; 2]), [0.0; 2]);
        }
    }

    #[test]
    fn bank_automation_is_finite_and_stereo_is_independent() {
        for rate in [8000.0, 48000.0, 192000.0, 1536000.0] {
            let mut bank = FilterBank::default();
            let mut settings = bank_settings(Topology::Serial);
            for i in 0..10000 {
                if i % 97 == 0 {
                    settings.filters[0] = FilterSettings {
                        mode: Mode::from_index(i % MODE_COUNT as i32),
                        cutoff: if i % 2 == 0 { f32::NAN } else { 25000.0 },
                        resonance: if i % 3 == 0 { f32::INFINITY } else { 20.0 },
                    };
                    settings.routing.topology = Topology::from_index(i % 2);
                    settings.routing.sources[0] = SourceRoute::from_index(i % 4);
                    bank.set(PreparedBank::new(settings, rate));
                }
                let mut sources = [[0.0; 2]; SOURCE_COUNT];
                sources[0] = [0.1, 0.0];
                let [left, right] = bank.process(sources);
                assert!(left.is_finite());
                assert_eq!(right, 0.0);
            }
        }
    }

    fn rms(mode: Mode, frequency: f64) -> f64 {
        let rate = 48000.0;
        let mut f = Filter::default();
        f.set(Prepared::new(mode, 1000.0, 0.707, rate));
        let mut power = 0.0;
        for i in 0..24000 {
            let x = (2.0 * std::f64::consts::PI * frequency * i as f64 / rate).sin() as f32;
            let [a, b] = f.process([x, x]);
            assert_eq!(a, b);
            if i >= 12000 {
                power += f64::from(a).powi(2);
            }
        }
        (power / 12000.0).sqrt()
    }

    #[test]
    fn modes_have_distinct_frequency_responses() {
        assert!(rms(Mode::LowPass, 100.0) > 0.65);
        assert!(rms(Mode::LowPass, 10000.0) < 0.02);
        assert!(rms(Mode::HighPass, 100.0) < 0.02);
        assert!(rms(Mode::HighPass, 10000.0) > 0.65);
        assert!(rms(Mode::Notch, 1000.0) < 0.001);
        assert!(rms(Mode::BandPass, 1000.0) > 0.45);
        // 24 dB/oct ladder attenuates highs much more steeply than 12 dB/oct SVF.
        assert!(rms(Mode::Ladder, 100.0) > 0.5);
        assert!(rms(Mode::Ladder, 10000.0) < 0.005);
        // Analog LP preserves low end while cutting highs cleanly.
        assert!(rms(Mode::AnalogLp, 100.0) > 0.5);
        assert!(rms(Mode::AnalogLp, 10000.0) < 0.03);
        // Comb and Formant stay finite and audible.
        assert!(rms(Mode::Comb, 1000.0) > 0.2);
        assert!(rms(Mode::Formant, 1000.0) > 0.05);
    }

    #[test]
    fn displayed_response_matches_the_rendered_filter() {
        for mode in [
            Mode::Bypass,
            Mode::LowPass,
            Mode::BandPass,
            Mode::HighPass,
            Mode::Notch,
        ] {
            for frequency in [100.0, 1000.0, 10000.0] {
                let measured = rms(mode, frequency);
                let expected = magnitude(mode, 1000.0, 0.707, 48000.0, frequency) / 2.0_f64.sqrt();
                assert!(
                    (measured - expected).abs() < 0.002,
                    "{mode:?} {frequency}: {measured} {expected}"
                );
            }
        }
    }

    #[test]
    fn bypass_and_automation_are_finite_and_stereo_is_independent() {
        let mut f = Filter::default();
        f.set(Prepared::new(Mode::Bypass, 1000.0, 0.707, 48000.0));
        assert_eq!(f.process([0.25, -0.5]), [0.25, -0.5]);
        f.set(Prepared::new(
            Mode::LowPass,
            f32::NAN,
            f32::INFINITY,
            48000.0,
        ));
        for i in 0..10000 {
            if i % 71 == 0 {
                f.set(Prepared::new(
                    Mode::from_index(i % MODE_COUNT as i32),
                    (i % 25000) as f32,
                    20.0,
                    48000.0,
                ));
            }
            let [left, right] = f.process([0.5, 0.0]);
            assert!(left.is_finite());
            assert_eq!(right, 0.0);
        }
    }
}
