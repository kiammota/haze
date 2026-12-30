// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Per-band dynamics with a band-limited detector and an optional sidechain.

use super::{Band, Memory, ParametricEq, Routing, Shape, MAX_BANDS, section, valid_rate};

const CONTROL_INTERVAL: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandDynamics {
    pub enabled: bool,
    pub threshold_db: f64,
    /// Signed maximum change in the band's gain above threshold.
    pub range_db: f64,
    pub ratio: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
}

impl Default for BandDynamics {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold_db: -18.0,
            range_db: -12.0,
            ratio: 4.0,
            attack_ms: 10.0,
            release_ms: 100.0,
        }
    }
}

impl BandDynamics {
    fn sanitized(self) -> Self {
        let finite = |v: f64, d: f64| if v.is_finite() { v } else { d };
        Self {
            threshold_db: finite(self.threshold_db, -18.0).clamp(-100.0, 0.0),
            range_db: finite(self.range_db, -12.0).clamp(-36.0, 36.0),
            ratio: finite(self.ratio, 4.0).clamp(1.0, 20.0),
            attack_ms: finite(self.attack_ms, 10.0).clamp(0.1, 2000.0),
            release_ms: finite(self.release_ms, 100.0).clamp(1.0, 5000.0),
            ..self
        }
    }
}

struct Detector {
    settings: BandDynamics,
    filter: super::Coefs,
    memory: [Memory; 2],
    envelope: f64,
    offset: f64,
    attack: f64,
    release: f64,
}

impl Detector {
    fn new(rate: f64) -> Self {
        let mut result = Self {
            settings: BandDynamics::default(),
            filter: super::Coefs::UNITY,
            memory: [Memory::default(); 2],
            envelope: 0.0,
            offset: 0.0,
            attack: 0.0,
            release: 0.0,
        };
        result.configure(Band::default(), BandDynamics::default(), rate);
        result
    }

    fn configure(&mut self, band: Band, settings: BandDynamics, rate: f64) {
        self.settings = settings;
        self.filter = section(Shape::BandPass, band.frequency, 0.0, band.q, rate);
        self.attack = 1.0 - (-1000.0 / (settings.attack_ms * rate)).exp();
        self.release = 1.0 - (-1000.0 / (settings.release_ms * rate)).exp();
        if !settings.enabled {
            self.memory = [Memory::default(); 2];
            self.envelope = 0.0;
            self.offset = 0.0;
        }
    }

    fn sample(&mut self, input: [f32; 2], routing: Routing) {
        let stereo = [f64::from(input[0]), f64::from(input[1])];
        let signal = match routing {
            Routing::Stereo => stereo,
            Routing::Left => [stereo[0], 0.0],
            Routing::Right => [0.0, stereo[1]],
            Routing::Mid => [(stereo[0] + stereo[1]) * 0.5, 0.0],
            Routing::Side => [(stereo[0] - stereo[1]) * 0.5, 0.0],
        };
        let a = self.memory[0].process(signal[0], self.filter);
        let b = self.memory[1].process(signal[1], self.filter);
        let power = if routing == Routing::Stereo {
            (a * a + b * b) * 0.5
        } else {
            a * a + b * b
        };
        let coefficient = if power > self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope += coefficient * (power - self.envelope);
    }

    fn update(&mut self) -> bool {
        let db = 10.0 * self.envelope.max(1e-20).log10();
        let amount = ((db - self.settings.threshold_db).max(0.0)
            * (1.0 - 1.0 / self.settings.ratio))
            .min(self.settings.range_db.abs())
            * self.settings.range_db.signum();
        if (amount - self.offset).abs() < 0.02 && amount != 0.0 {
            return false;
        }
        if amount == self.offset {
            return false;
        }
        self.offset = amount;
        true
    }
}

/// A parametric EQ with independent, stereo-linked band detectors. Coefficients
/// are retargeted at a bounded control rate and interpolated by the filter bank.
pub struct DynamicEq {
    rate: f64,
    eq: ParametricEq,
    bands: [Band; MAX_BANDS],
    detectors: [Detector; MAX_BANDS],
    active: u32,
    tick: usize,
}

impl DynamicEq {
    pub fn new(rate: f64) -> Self {
        let rate = valid_rate(rate);
        Self {
            rate,
            eq: ParametricEq::new(rate),
            bands: [Band::default(); MAX_BANDS],
            detectors: std::array::from_fn(|_| Detector::new(rate)),
            active: 0,
            tick: 0,
        }
    }

    pub fn set_band(&mut self, index: usize, band: Band, dynamics: BandDynamics) {
        let band = band.sanitized(self.rate);
        let dynamics = dynamics.sanitized();
        let old = self.bands[index];
        let detector = &mut self.detectors[index];
        if old == band && detector.settings == dynamics {
            return;
        }
        self.bands[index] = band;
        detector.configure(band, dynamics, self.rate);
        let active = band.enabled && dynamics.enabled && band.shape.supports_dynamics();
        if active {
            self.active |= 1 << index;
        } else {
            self.active &= !(1 << index);
            detector.offset = 0.0;
            detector.envelope = 0.0;
            detector.memory = [Memory::default(); 2];
        }
        self.eq.set_band(
            index,
            Band {
                gain_db: band.gain_db + detector.offset,
                ..band
            },
        );
    }

    /// Current dynamic gain contribution in dB, for the editor's activity display.
    pub fn activity(&self, index: usize) -> f64 {
        self.detectors[index].offset
    }

    pub fn snap(&mut self) {
        for i in 0..MAX_BANDS {
            let d = &mut self.detectors[i];
            d.envelope = 0.0;
            d.offset = 0.0;
            d.memory = [Memory::default(); 2];
            self.eq.set_band(i, self.bands[i]);
        }
        self.eq.snap();
        self.tick = 0;
    }

    pub fn process(&mut self, input: [f32; 2], sidechain: Option<[f32; 2]>) -> [f32; 2] {
        let mut active = self.active;
        while active != 0 {
            let i = active.trailing_zeros() as usize;
            active &= active - 1;
            let detector = &mut self.detectors[i];
            detector.sample(sidechain.unwrap_or(input), self.bands[i].routing);
            if self.tick == 0 && detector.update() {
                let band = self.bands[i];
                self.eq.set_band(
                    i,
                    Band {
                        gain_db: band.gain_db + detector.offset,
                        ..band
                    },
                );
            }
        }
        self.tick = (self.tick + 1) % CONTROL_INTERVAL;
        self.eq.process(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn tone(i: usize, hz: f64) -> f32 {
        (TAU * hz * i as f64 / 48000.0).sin() as f32
    }

    #[test]
    fn dynamic_band_reduces_only_its_frequency() {
        let mut eq = DynamicEq::new(48000.0);
        eq.set_band(
            0,
            Band {
                enabled: true,
                frequency: 1000.0,
                q: 2.0,
                ..Band::default()
            },
            BandDynamics {
                enabled: true,
                threshold_db: -24.0,
                range_db: -12.0,
                attack_ms: 1.0,
                ..BandDynamics::default()
            },
        );
        eq.snap();
        let (mut low, mut high) = (0.0_f64, 0.0_f64);
        for i in 0..48000 {
            let x = 0.4 * tone(i, 1000.0) + 0.2 * tone(i, 6000.0);
            let y = eq.process([x, x], None)[0];
            if i >= 36000 {
                low += f64::from(y) * f64::from(tone(i, 1000.0));
                high += f64::from(y) * f64::from(tone(i, 6000.0));
            }
        }
        let low_gain = 20.0 * (low.abs() / (12000.0 * 0.4 * 0.5)).log10();
        let high_gain = 20.0 * (high.abs() / (12000.0 * 0.2 * 0.5)).log10();
        assert!(low_gain < -9.0, "{low_gain}");
        assert!(high_gain.abs() < 0.5, "{high_gain}");
        assert!(eq.activity(0) < -11.0);
    }

    #[test]
    fn external_detector_does_not_add_audio_and_controls_gain() {
        let mut eq = DynamicEq::new(48000.0);
        eq.set_band(
            0,
            Band {
                enabled: true,
                frequency: 1000.0,
                ..Band::default()
            },
            BandDynamics {
                enabled: true,
                threshold_db: -20.0,
                range_db: -12.0,
                attack_ms: 1.0,
                ..BandDynamics::default()
            },
        );
        eq.snap();
        let mut energy = 0.0_f64;
        for i in 0..48000 {
            let x = 0.03 * tone(i, 1000.0);
            let side = 0.9 * tone(i, 1000.0);
            let y = eq.process([x, x], Some([side, side]))[0];
            if i >= 36000 {
                energy += f64::from(y).powi(2);
            }
        }
        let gain = 10.0 * (energy / (12000.0 * 0.03_f64.powi(2) * 0.5)).log10();
        assert!(gain < -9.0, "{gain}");
        eq.set_band(
            0,
            Band {
                enabled: true,
                frequency: 1000.0,
                ..Band::default()
            },
            BandDynamics::default(),
        );
        eq.snap();
        assert_eq!(eq.activity(0), 0.0);
        assert!((eq.process([0.2, -0.2], Some([1.0; 2]))[0] - 0.2).abs() < 1e-5);
    }
}
