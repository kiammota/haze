// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Parametric stereo filtering for new effects. The project-compatible HazeQ
//! uses its own stored parameter mapping in `engine::effects::eq`.

use std::f64::consts::{FRAC_PI_2, TAU};

mod dynamics;
mod linear;
pub use dynamics::{BandDynamics, DynamicEq};
pub use linear::{LinearKernel, LinearPhase};

pub const MAX_BANDS: usize = 24;
const MAX_SECTIONS: usize = 8;
const RAMP_SAMPLES: u32 = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Bell,
    LowShelf,
    HighShelf,
    LowCut,
    HighCut,
    Notch,
    BandPass,
    TiltShelf,
}

impl Shape {
    /// Only gain-bearing shapes can apply a dynamic gain contribution.
    pub fn supports_dynamics(self) -> bool {
        matches!(
            self,
            Self::Bell | Self::LowShelf | Self::HighShelf | Self::TiltShelf
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Routing {
    Stereo,
    Left,
    Right,
    Mid,
    Side,
}

/// Number of 12 dB/octave sections used by a cut, or the corresponding
/// number of cascaded sections for a bell or shelf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slope {
    Db12,
    Db24,
    Db36,
    Db48,
}

impl Slope {
    fn sections(self) -> usize {
        match self {
            Self::Db12 => 1,
            Self::Db24 => 2,
            Self::Db36 => 3,
            Self::Db48 => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub shape: Shape,
    pub routing: Routing,
    pub slope: Slope,
    pub frequency: f64,
    pub gain_db: f64,
    pub q: f64,
    pub enabled: bool,
    pub solo: bool,
}

impl Default for Band {
    fn default() -> Self {
        Self {
            shape: Shape::Bell,
            routing: Routing::Stereo,
            slope: Slope::Db12,
            frequency: 1000.0,
            gain_db: 0.0,
            q: std::f64::consts::FRAC_1_SQRT_2,
            enabled: false,
            solo: false,
        }
    }
}

impl Band {
    fn sanitized(self, rate: f64) -> Self {
        let finite = |value: f64, fallback: f64| if value.is_finite() { value } else { fallback };
        Self {
            frequency: finite(self.frequency, 1000.0).clamp(10.0, rate * 0.49),
            gain_db: finite(self.gain_db, 0.0).clamp(-36.0, 36.0),
            q: finite(self.q, std::f64::consts::FRAC_1_SQRT_2).clamp(0.1, 24.0),
            ..self
        }
    }

    /// Magnitude response of this band in dB. The same coefficients are used
    /// by the audio processor and the editor's response curve.
    pub fn response_db(self, frequency: f64, rate: f64) -> f64 {
        self.response(rate).db(frequency)
    }

    /// Prepare coefficients once when sampling a curve at many frequencies.
    pub fn response(self, rate: f64) -> Response {
        let rate = valid_rate(rate);
        Response {
            coefficients: design(self.sanitized(rate), rate),
            rate,
        }
    }
}

pub struct Response {
    coefficients: Design,
    rate: f64,
}

impl Response {
    pub fn db(&self, frequency: f64) -> f64 {
        self.coefficients.values[..self.coefficients.len]
            .iter()
            .map(|c| {
                10.0 * c
                    .power(TAU * frequency.clamp(0.0, self.rate * 0.5) / self.rate)
                    .max(1e-30)
                    .log10()
            })
            .sum()
    }

    /// The band as a stereo transfer matrix, including phase and routing.
    pub fn stereo(&self, frequency: f64, routing: Routing) -> StereoResponse {
        let w = TAU * frequency.clamp(0.0, self.rate * 0.5) / self.rate;
        let h = self.coefficients.values[..self.coefficients.len]
            .iter()
            .fold(Complex::ONE, |h, c| h * c.transfer(w));
        let (one, zero) = (Complex::ONE, Complex::ZERO);
        let matrix = match routing {
            Routing::Stereo => [[h, zero], [zero, h]],
            Routing::Left => [[h, zero], [zero, one]],
            Routing::Right => [[one, zero], [zero, h]],
            Routing::Mid => {
                let a = (h + one) * Complex::HALF;
                let b = (h - one) * Complex::HALF;
                [[a, b], [b, a]]
            }
            Routing::Side => {
                let a = (h + one) * Complex::HALF;
                let b = (one - h) * Complex::HALF;
                [[a, b], [b, a]]
            }
        };
        StereoResponse(matrix)
    }
}

#[derive(Clone, Copy)]
struct Complex(f64, f64);

impl Complex {
    const ZERO: Self = Self(0.0, 0.0);
    const ONE: Self = Self(1.0, 0.0);
    const HALF: Self = Self(0.5, 0.0);
    fn power(self) -> f64 {
        self.0 * self.0 + self.1 * self.1
    }
}

impl std::ops::Add for Complex {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0, self.1 + rhs.1)
    }
}
impl std::ops::Sub for Complex {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0, self.1 - rhs.1)
    }
}
impl std::ops::Mul for Complex {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        Self(
            self.0 * rhs.0 - self.1 * rhs.1,
            self.0 * rhs.1 + self.1 * rhs.0,
        )
    }
}

/// Complex stereo response. Cascading matrices preserves phase relationships
/// when differently routed bands interact.
#[derive(Clone, Copy)]
pub struct StereoResponse([[Complex; 2]; 2]);

impl StereoResponse {
    pub const UNITY: Self = Self([[Complex::ONE, Complex::ZERO], [Complex::ZERO, Complex::ONE]]);

    /// Apply `next` after this response.
    pub fn then(self, next: Self) -> Self {
        let a = self.0;
        let b = next.0;
        Self(std::array::from_fn(|i| {
            std::array::from_fn(|j| b[i][0] * a[0][j] + b[i][1] * a[1][j])
        }))
    }

    /// RMS response for uncorrelated input channels, or the selected channel
    /// in the requested stereo or mid/side basis.
    pub fn db(self, routing: Routing) -> f64 {
        let [[a, b], [c, d]] = self.0;
        let power = match routing {
            Routing::Stereo => (a.power() + b.power() + c.power() + d.power()) * 0.5,
            Routing::Left => a.power() + b.power(),
            Routing::Right => c.power() + d.power(),
            Routing::Mid => {
                ((a + b + c + d) * Complex::HALF).power()
                    + ((a - b + c - d) * Complex::HALF).power()
            }
            Routing::Side => {
                ((a + b - c - d) * Complex::HALF).power()
                    + ((a - b - c + d) * Complex::HALF).power()
            }
        };
        10.0 * power.max(1e-30).log10()
    }
}

fn valid_rate(rate: f64) -> f64 {
    if rate.is_finite() {
        rate.clamp(1000.0, 768_000.0)
    } else {
        48_000.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Coefs([f64; 5]);

impl Coefs {
    const UNITY: Self = Self([1.0, 0.0, 0.0, 0.0, 0.0]);

    fn normalized(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Self([b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0])
    }

    fn power(self, w: f64) -> f64 {
        let [b0, b1, b2, a1, a2] = self.0;
        let (s, c) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let nr = b0 + b1 * c + b2 * c2;
        let ni = b1 * s + b2 * s2;
        let dr = 1.0 + a1 * c + a2 * c2;
        let di = a1 * s + a2 * s2;
        (nr * nr + ni * ni) / (dr * dr + di * di).max(1e-30)
    }

    fn transfer(self, w: f64) -> Complex {
        let [b0, b1, b2, a1, a2] = self.0;
        let (s, c) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let n = Complex(b0 + b1 * c + b2 * c2, -b1 * s - b2 * s2);
        let d = Complex(1.0 + a1 * c + a2 * c2, -a1 * s - a2 * s2);
        let inv = 1.0 / d.power().max(1e-30);
        (n * Complex(d.0, -d.1)) * Complex(inv, 0.0)
    }

    fn step_to(self, target: Self, count: u32) -> Self {
        Self(std::array::from_fn(|i| {
            (target.0[i] - self.0[i]) / f64::from(count)
        }))
    }

    fn advance(&mut self, step: Self) {
        for (value, step) in self.0.iter_mut().zip(step.0) {
            *value += step;
        }
    }
}

fn section(shape: Shape, frequency: f64, gain: f64, q: f64, rate: f64) -> Coefs {
    let (s, c) = (TAU * frequency / rate).sin_cos();
    let alpha = s / (2.0 * q);
    let a = 10.0_f64.powf(gain / 40.0);
    match shape {
        Shape::Bell => Coefs::normalized(
            1.0 + alpha * a,
            -2.0 * c,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * c,
            1.0 - alpha / a,
        ),
        Shape::LowCut => Coefs::normalized(
            (1.0 + c) * 0.5,
            -(1.0 + c),
            (1.0 + c) * 0.5,
            1.0 + alpha,
            -2.0 * c,
            1.0 - alpha,
        ),
        Shape::HighCut => Coefs::normalized(
            (1.0 - c) * 0.5,
            1.0 - c,
            (1.0 - c) * 0.5,
            1.0 + alpha,
            -2.0 * c,
            1.0 - alpha,
        ),
        Shape::Notch => Coefs::normalized(1.0, -2.0 * c, 1.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha),
        Shape::BandPass => {
            Coefs::normalized(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
        }
        Shape::LowShelf | Shape::HighShelf => {
            let beta = 2.0 * a.sqrt() * alpha;
            let p = a + 1.0;
            let m = a - 1.0;
            if shape == Shape::LowShelf {
                Coefs::normalized(
                    a * (p - m * c + beta),
                    2.0 * a * (m - p * c),
                    a * (p - m * c - beta),
                    p + m * c + beta,
                    -2.0 * (m + p * c),
                    p + m * c - beta,
                )
            } else {
                Coefs::normalized(
                    a * (p + m * c + beta),
                    -2.0 * a * (m + p * c),
                    a * (p + m * c - beta),
                    p - m * c + beta,
                    2.0 * (m - p * c),
                    p - m * c - beta,
                )
            }
        }
        Shape::TiltShelf => unreachable!(),
    }
}

struct Design {
    values: [Coefs; MAX_SECTIONS],
    len: usize,
}

fn design(band: Band, rate: f64) -> Design {
    let n = band.slope.sections();
    let mut d = Design {
        values: [Coefs::UNITY; MAX_SECTIONS],
        len: 0,
    };
    if band.shape == Shape::TiltShelf {
        for i in 0..n {
            d.values[2 * i] = section(
                Shape::LowShelf,
                band.frequency,
                -band.gain_db / (2.0 * n as f64),
                band.q,
                rate,
            );
            d.values[2 * i + 1] = section(
                Shape::HighShelf,
                band.frequency,
                band.gain_db / (2.0 * n as f64),
                band.q,
                rate,
            );
        }
        d.len = 2 * n;
    } else {
        for (i, value) in d.values[..n].iter_mut().enumerate() {
            let cut = matches!(band.shape, Shape::LowCut | Shape::HighCut);
            let q = if cut && n > 1 {
                // Butterworth pole pairs, scaled by the requested resonance.
                let order = 2 * n;
                band.q
                    / std::f64::consts::FRAC_1_SQRT_2
                    / (2.0 * (FRAC_PI_2 * (2 * i + 1) as f64 / order as f64).cos())
            } else {
                band.q
            };
            *value = section(band.shape, band.frequency, band.gain_db / n as f64, q, rate);
        }
        d.len = n;
    }
    d
}

#[derive(Clone, Copy, Default)]
struct Memory {
    z1: f64,
    z2: f64,
}

impl Memory {
    fn process(&mut self, input: f64, coefs: Coefs) -> f64 {
        let [b0, b1, b2, a1, a2] = coefs.0;
        let output = b0 * input + self.z1;
        self.z1 = b1 * input - a1 * output + self.z2;
        self.z2 = b2 * input - a2 * output;
        // Avoid denormal slowdowns in long silent tails.
        if self.z1.abs() < 1e-24 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-24 {
            self.z2 = 0.0;
        }
        output
    }
}

#[derive(Clone, Copy)]
struct FilterPath {
    routing: Routing,
    coefs: [Coefs; MAX_SECTIONS],
    target: [Coefs; MAX_SECTIONS],
    step: [Coefs; MAX_SECTIONS],
    memory: [[Memory; 2]; MAX_SECTIONS],
    sections: usize,
    remaining: u32,
}

impl Default for FilterPath {
    fn default() -> Self {
        Self {
            routing: Routing::Stereo,
            coefs: [Coefs::UNITY; MAX_SECTIONS],
            target: [Coefs::UNITY; MAX_SECTIONS],
            step: [Coefs([0.0; 5]); MAX_SECTIONS],
            memory: [[Memory::default(); 2]; MAX_SECTIONS],
            sections: 0,
            remaining: 0,
        }
    }
}

impl FilterPath {
    fn configure(&mut self, band: Band, design: &Design, immediate: bool) {
        self.routing = band.routing;
        self.sections = design.len;
        self.target = design.values;
        if immediate {
            self.coefs = self.target;
            self.remaining = 0;
        } else {
            self.step =
                std::array::from_fn(|i| self.coefs[i].step_to(self.target[i], RAMP_SAMPLES));
            self.remaining = RAMP_SAMPLES;
        }
    }

    fn process(&mut self, input: [f64; 2]) -> [f64; 2] {
        if self.remaining > 0 {
            for i in 0..self.sections {
                self.coefs[i].advance(self.step[i]);
            }
            self.remaining -= 1;
            if self.remaining == 0 {
                self.coefs = self.target;
            }
        }
        let mut signal = match self.routing {
            Routing::Stereo => input,
            Routing::Left => [input[0], 0.0],
            Routing::Right => [0.0, input[1]],
            Routing::Mid | Routing::Side => {
                [(input[0] + input[1]) * 0.5, (input[0] - input[1]) * 0.5]
            }
        };
        let channels = match self.routing {
            Routing::Stereo => [true, true],
            Routing::Left | Routing::Mid => [true, false],
            Routing::Right | Routing::Side => [false, true],
        };
        for i in 0..self.sections {
            for ch in 0..2 {
                if channels[ch] {
                    signal[ch] = self.memory[i][ch].process(signal[ch], self.coefs[i]);
                }
            }
        }
        match self.routing {
            Routing::Stereo => signal,
            Routing::Left => [signal[0], input[1]],
            Routing::Right => [input[0], signal[1]],
            Routing::Mid | Routing::Side => [signal[0] + signal[1], signal[0] - signal[1]],
        }
    }
}

struct BandProcessor {
    band: Band,
    path: FilterPath,
    previous: Option<FilterPath>,
    pending: Option<(Band, f64)>,
    fade: u32,
    wet: f64,
    wet_target: f64,
    active: bool,
}

impl Default for BandProcessor {
    fn default() -> Self {
        Self {
            band: Band::default(),
            path: FilterPath::default(),
            previous: None,
            pending: None,
            fade: 0,
            wet: 0.0,
            wet_target: 0.0,
            active: false,
        }
    }
}

impl BandProcessor {
    fn configure(&mut self, band: Band, rate: f64) {
        self.band = band;
        if self.fade > 0 {
            // Finish the current routing change before starting the next one.
            self.pending = Some((band, rate));
            return;
        }
        let design = design(band, rate);
        let structural = self.path.routing != band.routing || self.path.sections != design.len;
        if structural && self.wet > 0.0 {
            self.previous = Some(self.path);
            self.path = FilterPath::default();
            self.fade = RAMP_SAMPLES;
        } else if structural {
            self.path.memory = [[Memory::default(); 2]; MAX_SECTIONS];
        }
        self.path
            .configure(band, &design, structural || self.wet == 0.0);
    }

    fn process(&mut self, input: [f64; 2]) -> [f64; 2] {
        let delta = 1.0 / f64::from(RAMP_SAMPLES);
        self.wet += (self.wet_target - self.wet).clamp(-delta, delta);
        if self.wet == 0.0 {
            if self.active {
                self.path.memory = [[Memory::default(); 2]; MAX_SECTIONS];
                self.previous = None;
                self.fade = 0;
                if let Some((band, rate)) = self.pending.take() {
                    self.configure(band, rate);
                }
                self.active = false;
            }
            return input;
        }
        self.active = true;
        let mut output = self.path.process(input);
        if let Some(previous) = &mut self.previous {
            let old = previous.process(input);
            let mix = 1.0 - f64::from(self.fade) * delta;
            for ch in 0..2 {
                output[ch] = old[ch] + mix * (output[ch] - old[ch]);
            }
            self.fade -= 1;
            if self.fade == 0 {
                self.previous = None;
                if let Some((band, rate)) = self.pending.take() {
                    self.configure(band, rate);
                }
            }
        }
        std::array::from_fn(|ch| input[ch] + self.wet * (output[ch] - input[ch]))
    }
}

/// A fixed-capacity, allocation-free stereo cascade. Configure only changed
/// bands from the control/automation path. Processing never allocates.
pub struct ParametricEq {
    rate: f64,
    bands: [BandProcessor; MAX_BANDS],
}

impl ParametricEq {
    pub fn new(rate: f64) -> Self {
        Self {
            rate: valid_rate(rate),
            bands: std::array::from_fn(|_| BandProcessor::default()),
        }
    }

    pub fn band(&self, index: usize) -> Band {
        self.bands[index].band
    }

    pub fn set_band(&mut self, index: usize, band: Band) {
        let band = band.sanitized(self.rate);
        if self.bands[index].band == band {
            return;
        }
        self.bands[index].configure(band, self.rate);
        let solo = self.bands.iter().any(|p| p.band.enabled && p.band.solo);
        for p in &mut self.bands {
            p.wet_target = if p.band.enabled && (!solo || p.band.solo) {
                1.0
            } else {
                0.0
            };
        }
    }

    /// Start a prepared stream directly at its persisted settings.
    pub fn snap(&mut self) {
        for p in &mut self.bands {
            let design = design(p.band, self.rate);
            p.path.configure(p.band, &design, true);
            p.path.memory = [[Memory::default(); 2]; MAX_SECTIONS];
            p.previous = None;
            p.pending = None;
            p.fade = 0;
            p.wet = p.wet_target;
            p.active = p.wet != 0.0;
        }
    }

    pub fn process(&mut self, mut input: [f32; 2]) -> [f32; 2] {
        let mut signal = [f64::from(input[0]), f64::from(input[1])];
        for band in &mut self.bands {
            signal = band.process(signal);
        }
        input[0] = signal[0] as f32;
        input[1] = signal[1] as f32;
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    fn band(shape: Shape, gain_db: f64) -> Band {
        Band {
            shape,
            gain_db,
            enabled: true,
            ..Band::default()
        }
    }

    fn measured_gain(b: Band, frequency: f64) -> f64 {
        let mut eq = ParametricEq::new(RATE);
        eq.set_band(0, b);
        eq.snap();
        let mut input_energy = 0.0;
        let mut output_energy = 0.0;
        for i in 0..48_000 {
            let x = (TAU * frequency * i as f64 / RATE).sin() as f32;
            let y = eq.process([x, x])[0];
            if i >= 24_000 {
                input_energy += f64::from(x).powi(2);
                output_energy += f64::from(y).powi(2);
            }
        }
        10.0 * (output_energy / input_energy).log10()
    }

    #[test]
    fn response_matches_rendered_signal_for_every_shape_and_slope() {
        for shape in [
            Shape::Bell,
            Shape::LowShelf,
            Shape::HighShelf,
            Shape::LowCut,
            Shape::HighCut,
            Shape::Notch,
            Shape::BandPass,
            Shape::TiltShelf,
        ] {
            for slope in [Slope::Db12, Slope::Db24, Slope::Db36, Slope::Db48] {
                let b = Band {
                    slope,
                    ..band(shape, 12.0)
                };
                for frequency in [125.0, 1000.0, 4000.0] {
                    // At the exact center a notch's ideal response is zero.
                    if shape == Shape::Notch && frequency == 1000.0 {
                        continue;
                    }
                    let expected = b.response_db(frequency, RATE);
                    let actual = measured_gain(b, frequency);
                    // A float input's quantization floor dominates very deep cuts.
                    let matches = if expected < -110.0 {
                        actual < -109.0
                    } else {
                        (actual - expected).abs() < 0.15
                    };
                    assert!(
                        matches,
                        "{shape:?} {slope:?} {frequency}: {actual} vs {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn bell_and_shelf_levels_and_cut_slopes_are_correct() {
        assert!((band(Shape::Bell, 18.0).response_db(1000.0, RATE) - 18.0).abs() < 1e-8);
        assert!((band(Shape::LowShelf, -12.0).response_db(0.0, RATE) + 12.0).abs() < 1e-7);
        assert!((band(Shape::HighShelf, 12.0).response_db(RATE * 0.5, RATE) - 12.0).abs() < 1e-7);
        for slope in [Slope::Db12, Slope::Db24, Slope::Db36, Slope::Db48] {
            let b = Band {
                slope,
                ..band(Shape::LowCut, 0.0)
            };
            assert!((b.response_db(1000.0, RATE) + 3.0103).abs() < 0.001);
            assert!(b.response_db(100.0, RATE) < -35.0 * slope.sections() as f64);
        }
    }

    #[test]
    fn routing_preserves_unselected_channels_and_components() {
        for routing in [Routing::Left, Routing::Right, Routing::Mid, Routing::Side] {
            let mut eq = ParametricEq::new(RATE);
            eq.set_band(
                0,
                Band {
                    routing,
                    ..band(Shape::Bell, 12.0)
                },
            );
            eq.snap();
            let mut delta = [0.0_f32; 2];
            for i in 0..4096 {
                let x = (TAU * 1000.0 * i as f64 / RATE).sin() as f32;
                let input = match routing {
                    Routing::Left => [x, 0.0],
                    Routing::Right => [0.0, x],
                    Routing::Mid => [x, x],
                    Routing::Side => [x, -x],
                    Routing::Stereo => unreachable!(),
                };
                let out = eq.process(input);
                if i > 2048 {
                    delta[0] += (out[0] - input[0]).abs();
                    delta[1] += (out[1] - input[1]).abs();
                }
            }
            match routing {
                Routing::Left => assert!(delta[0] > 100.0 && delta[1] < 1e-5),
                Routing::Right => assert!(delta[1] > 100.0 && delta[0] < 1e-5),
                Routing::Mid | Routing::Side => {
                    assert!(delta[0] > 100.0 && (delta[0] - delta[1]).abs() < 1e-5)
                }
                Routing::Stereo => unreachable!(),
            }
        }
    }

    #[test]
    fn solo_bypass_and_automation_are_bounded() {
        let mut eq = ParametricEq::new(RATE);
        let first = band(Shape::Bell, 18.0);
        let second = Band {
            frequency: 4000.0,
            solo: true,
            ..band(Shape::Bell, -18.0)
        };
        eq.set_band(0, first);
        eq.set_band(1, second);
        eq.snap();
        assert_eq!(eq.bands[0].wet, 0.0);
        assert_eq!(eq.bands[1].wet, 1.0);
        for i in 0..20_000 {
            if i % 31 == 0 {
                eq.set_band(
                    0,
                    Band {
                        frequency: 10.0 + (i % 20_000) as f64,
                        q: 24.0,
                        gain_db: if i % 2 == 0 { 36.0 } else { -36.0 },
                        solo: true,
                        ..first
                    },
                );
                eq.set_band(
                    1,
                    Band {
                        solo: false,
                        enabled: i % 2 == 0,
                        ..second
                    },
                );
            }
            let x = (i as f32 * 0.17).sin() * 0.1;
            let out = eq.process([x, -x]);
            assert!(
                out.iter().all(|x| x.is_finite() && x.abs() < 100.0),
                "{i}: {out:?}"
            );
        }
    }

    #[test]
    fn routing_and_slope_changes_crossfade_without_a_step() {
        let mut eq = ParametricEq::new(RATE);
        let original = Band {
            routing: Routing::Left,
            ..band(Shape::LowShelf, 12.0)
        };
        eq.set_band(0, original);
        eq.snap();
        let mut last = [0.0; 2];
        for _ in 0..8192 {
            last = eq.process([0.1, 0.1]);
        }
        eq.set_band(
            0,
            Band {
                routing: Routing::Right,
                slope: Slope::Db24,
                ..original
            },
        );
        let first = eq.process([0.1, 0.1]);
        assert!((first[0] - last[0]).abs() < 1e-5 && (first[1] - last[1]).abs() < 1e-5);
        // A second structural change during the fade must not interrupt it.
        eq.set_band(
            0,
            Band {
                routing: Routing::Mid,
                slope: Slope::Db36,
                ..original
            },
        );
        for _ in 0..8192 {
            let out = eq.process([0.1, 0.1]);
            assert!(out.iter().all(|x| x.is_finite() && x.abs() < 1.0));
        }
        assert!(eq.bands[0].previous.is_none() && eq.bands[0].pending.is_none());
        assert_eq!(eq.bands[0].path.routing, Routing::Mid);
    }

    #[test]
    fn stereo_matrix_matches_rendered_mixed_routing() {
        let bands = [
            Band {
                routing: Routing::Left,
                ..band(Shape::LowShelf, 9.0)
            },
            Band {
                routing: Routing::Mid,
                frequency: 1800.0,
                ..band(Shape::Bell, -12.0)
            },
            Band {
                routing: Routing::Side,
                frequency: 700.0,
                ..band(Shape::HighShelf, 6.0)
            },
        ];
        let hz = 1200.0;
        let response = bands.iter().fold(StereoResponse::UNITY, |sum, b| {
            sum.then(b.response(RATE).stereo(hz, b.routing))
        });
        for route in [Routing::Left, Routing::Right, Routing::Mid, Routing::Side] {
            let mut power = 0.0;
            let mut reference = 0.0;
            for excitation in 0..2 {
                let mut eq = ParametricEq::new(RATE);
                for (i, b) in bands.iter().enumerate() {
                    eq.set_band(i, *b);
                }
                eq.snap();
                for i in 0..48_000 {
                    let x = (TAU * hz * i as f64 / RATE).sin() as f32;
                    let input = match (route, excitation) {
                        (Routing::Left | Routing::Right, 0) => [x, 0.0],
                        (Routing::Left | Routing::Right, _) => [0.0, x],
                        (_, 0) => [x, x],
                        _ => [x, -x],
                    };
                    let y = eq.process(input);
                    if i >= 24_000 {
                        let v = match route {
                            Routing::Left => y[0],
                            Routing::Right => y[1],
                            Routing::Mid => (y[0] + y[1]) * 0.5,
                            Routing::Side => (y[0] - y[1]) * 0.5,
                            Routing::Stereo => unreachable!(),
                        };
                        power += f64::from(v).powi(2);
                        if excitation == 0 {
                            reference += f64::from(x).powi(2);
                        }
                    }
                }
            }
            let measured = 10.0 * (power / reference).log10();
            assert!(
                (measured - response.db(route)).abs() < 0.02,
                "{route:?}: {measured} vs {}",
                response.db(route)
            );
        }
    }
}
