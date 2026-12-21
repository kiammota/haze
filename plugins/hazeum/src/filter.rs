// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Per-voice stereo topology-preserving state-variable filters and source routing.
//! Coefficients are prepared outside the sample loop and smoothed over 5 ms.

/// Source order is oscillator A, B, C, sub, and noise.
pub const SOURCE_COUNT: usize = 5;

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
        Self { topology: Topology::Serial, sources: [SourceRoute::Filter1; SOURCE_COUNT] }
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
        Self { mode: Mode::Bypass, cutoff: 12000.0, resonance: 0.707 }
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
}

impl Mode {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::LowPass,
            2 => Self::BandPass,
            3 => Self::HighPass,
            4 => Self::Notch,
            _ => Self::Bypass,
        }
    }

    fn weights(self) -> [f64; 5] {
        let index = match self {
            Self::Bypass => 0,
            Self::LowPass => 1,
            Self::BandPass => 2,
            Self::HighPass => 3,
            Self::Notch => 4,
        };
        std::array::from_fn(|i| f64::from(i == index))
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    integrator_1: f64,
    integrator_2: f64,
}

impl State {
    fn process(&mut self, x: f64, coefficients: [f64; 4], weights: [f64; 5]) -> f64 {
        let [a1, a2, a3, k] = coefficients;
        let v3 = x - self.integrator_2;
        let band = a1 * self.integrator_1 + a2 * v3;
        let low = self.integrator_2 + a2 * self.integrator_1 + a3 * v3;
        self.integrator_1 = 2.0 * band - self.integrator_1;
        self.integrator_2 = 2.0 * low - self.integrator_2;
        let high = x - k * band - low;
        let outputs = [x, low, band, high, low + high];
        outputs.iter().zip(weights).map(|(sample, weight)| sample * weight).sum()
    }
}

#[derive(Clone, Copy, Default)]
struct Shape {
    coefficients: [f64; 4],
    weights: [f64; 5],
}

impl Shape {
    fn new(mode: Mode, hz: f32, q: f32, rate: f64) -> Self {
        let rate = if rate.is_finite() && rate >= 8000.0 { rate } else { 48000.0 };
        let hz = if hz.is_finite() { f64::from(hz).clamp(10.0, rate * 0.45) } else { 1000.0 };
        let q = if q.is_finite() { f64::from(q).clamp(0.5, 20.0) } else { 0.707 };
        let g = (std::f64::consts::PI * hz / rate).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        Self { coefficients: [a1, a2, g * a2, k], weights: mode.weights() }
    }
}

/// Steady-state magnitude of the same bilinear filter used by the voice renderer.
pub fn magnitude(mode: Mode, cutoff: f32, q: f32, rate: f64, frequency: f64) -> f64 {
    let rate = if rate.is_finite() && rate >= 8000.0 { rate } else { 48000.0 };
    let cutoff = if cutoff.is_finite() { f64::from(cutoff).clamp(10.0, rate * 0.45) } else { 1000.0 };
    let q = if q.is_finite() { f64::from(q).clamp(0.5, 20.0) } else { 0.707 };
    if mode == Mode::Bypass {
        return 1.0;
    }
    let g = (std::f64::consts::PI * cutoff / rate).tan();
    let r = (std::f64::consts::PI * frequency.clamp(0.0, rate * 0.499) / rate).tan() / g;
    let real = 1.0 - r * r;
    let imaginary = r / q;
    let numerator = match mode {
        Mode::Bypass => return 1.0,
        Mode::LowPass => 1.0,
        Mode::BandPass => r,
        Mode::HighPass => r * r,
        Mode::Notch => real.abs(),
    };
    numerator / real.hypot(imaginary).max(1e-12)
}

/// Coefficients shared by all voices for a render segment.
#[derive(Clone, Copy)]
pub struct Prepared {
    shape: Shape,
    smoothing: f64,
}

impl Prepared {
    pub fn new(mode: Mode, hz: f32, q: f32, rate: f64) -> Self {
        let rate = if rate.is_finite() && rate >= 8000.0 { rate } else { 48000.0 };
        Self { shape: Shape::new(mode, hz, q, rate), smoothing: 1.0 - (-1.0 / (rate * 0.005)).exp() }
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
        if !self.initialized || (self.current.weights == Mode::Bypass.weights() && self.target.weights[0] == 1.0) {
            self.current = self.target;
            self.initialized = true;
        }
    }

    #[inline]
    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        if self.current.weights == Mode::Bypass.weights() && self.target.weights[0] == 1.0 {
            return input;
        }
        fn smooth(current: &mut [f64], target: &[f64], k: f64) {
            for (v, &t) in current.iter_mut().zip(target) {
                *v = if (t - *v).abs() < 1e-7 { t } else { *v + (t - *v) * k };
            }
        }
        smooth(&mut self.current.coefficients, &self.target.coefficients, self.smoothing);
        smooth(&mut self.current.weights, &self.target.weights, self.smoothing);
        if self.current.weights == Mode::Bypass.weights() {
            // A later transition out of bypass must not revive an old tail.
            self.channels = [State::default(); 2];
            return input;
        }
        std::array::from_fn(|ch| {
            self.channels[ch].process(f64::from(input[ch]), self.current.coefficients, self.current.weights) as f32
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
        let filters = settings.filters.map(|f| Prepared::new(f.mode, f.cutoff, f.resonance, rate));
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
            self.target_gains = self.routing.sources.map(|route| route.gains(self.routing.topology).map(f64::from));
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
            smooth(&mut self.serial, f64::from(self.routing.topology == Topology::Serial), self.smoothing);
            for ((source, gains), target) in sources.iter().zip(&mut self.gains).zip(self.target_gains) {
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
        let second = self.filters[1].process([second[0] + first[0] * serial, second[1] + first[1] * serial]);
        [[first[0] * (1.0 - serial) + second[0], first[1] * (1.0 - serial) + second[1]], dry]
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
                FilterSettings { mode: Mode::LowPass, cutoff: 900.0, resonance: 1.2 },
                FilterSettings { mode: Mode::HighPass, cutoff: 2400.0, resonance: 0.9 },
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
        assert_eq!(settings.routing.sources, [SourceRoute::Filter1; SOURCE_COUNT]);
        assert_eq!(settings.filters[1].mode, Mode::Bypass);
        let mut bank = FilterBank::default();
        bank.set(PreparedBank::new(settings, 48000.0));
        let sources = [[0.2, -0.3], [0.1, 0.5], [-0.4, 0.2], [0.01, 0.02], [0.3, -0.1]];
        close(bank.process(sources), sources.into_iter().fold([0.0; 2], add));
    }

    #[test]
    fn serial_and_parallel_match_independent_stereo_filters() {
        for topology in [Topology::Serial, Topology::Parallel] {
            let settings = bank_settings(topology);
            let mut bank = FilterBank::default();
            bank.set(PreparedBank::new(settings, 48000.0));
            let mut filters = [Filter::default(); 2];
            for (filter, config) in filters.iter_mut().zip(settings.filters) {
                filter.set(Prepared::new(config.mode, config.cutoff, config.resonance, 48000.0));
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
            let sources = [[0.25, -0.1], [0.1, 0.2], [-0.3, 0.1], [0.2, -0.1], [-0.1, 0.3]];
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
                        mode: Mode::from_index(i % 5),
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
    }

    #[test]
    fn displayed_response_matches_the_rendered_filter() {
        for mode in [Mode::Bypass, Mode::LowPass, Mode::BandPass, Mode::HighPass, Mode::Notch] {
            for frequency in [100.0, 1000.0, 10000.0] {
                let measured = rms(mode, frequency);
                let expected = magnitude(mode, 1000.0, 0.707, 48000.0, frequency) / 2.0_f64.sqrt();
                assert!((measured - expected).abs() < 0.002, "{mode:?} {frequency}: {measured} {expected}");
            }
        }
    }

    #[test]
    fn bypass_and_automation_are_finite_and_stereo_is_independent() {
        let mut f = Filter::default();
        f.set(Prepared::new(Mode::Bypass, 1000.0, 0.707, 48000.0));
        assert_eq!(f.process([0.25, -0.5]), [0.25, -0.5]);
        f.set(Prepared::new(Mode::LowPass, f32::NAN, f32::INFINITY, 48000.0));
        for i in 0..10000 {
            if i % 71 == 0 {
                f.set(Prepared::new(Mode::from_index(i % 5), (i % 25000) as f32, 20.0, 48000.0));
            }
            let [left, right] = f.process([0.5, 0.0]);
            assert!(left.is_finite());
            assert_eq!(right, 0.0);
        }
    }
}
