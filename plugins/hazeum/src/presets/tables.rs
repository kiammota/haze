// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Deterministic, band-limited additive wavetable generators for the factory bank.

use std::f64::consts::TAU;
use std::sync::OnceLock;

use dsp::wavetable::{Wavetable, TABLE_SIZE};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TableShape {
    Legacy,
    Round,
    Brass,
    Reed,
    Glass,
    Vox,
    Hollow,
    Wire,
    Air,
    Organ,
    AnalogSaw,
    PulsePwm,
    FmBell,
    AcidSquelch,
    PianoHammer,
    ElectricTine,
    BowedString,
    AccordionReed,
}

impl TableShape {
    pub const ALL_ORIGINAL: &'static [Self] = &[
        Self::Round,
        Self::Brass,
        Self::Reed,
        Self::Glass,
        Self::Vox,
        Self::Hollow,
        Self::Wire,
        Self::Air,
        Self::Organ,
        Self::AnalogSaw,
        Self::PulsePwm,
        Self::FmBell,
        Self::AcidSquelch,
        Self::PianoHammer,
        Self::ElectricTine,
        Self::BowedString,
        Self::AccordionReed,
    ];

    fn amplitude(self, harmonic: usize, morph: f64) -> f64 {
        let n = harmonic as f64;
        match self {
            Self::Legacy => unreachable!(),
            Self::Round => match harmonic {
                1 => 1.0,
                2 => 0.06 + 0.27 * morph,
                3 => 0.22 * morph,
                5 => 0.08 * morph,
                _ => 0.0,
            },
            Self::Brass => (0.32 + 0.68 * morph) / n.powf(0.75 + 0.7 * (1.0 - morph)),
            Self::Reed => {
                let parity = if harmonic % 2 == 1 {
                    1.0
                } else {
                    0.12 + 0.6 * morph
                };
                parity / n.powf(1.8 - 0.9 * morph)
            }
            Self::Glass => match harmonic {
                1 => 1.0,
                2 => 0.1 * morph,
                3 => 0.18 + 0.55 * morph,
                5 => 0.08 + 0.38 * morph,
                7 => 0.25 * morph,
                11 => 0.12 * morph,
                _ => 0.0,
            },
            Self::Vox => {
                let peak = 3.0 + 9.0 * morph;
                (-((n - peak) / 2.0).powi(2)).exp() / n.sqrt()
                    + if harmonic == 1 { 0.45 } else { 0.0 }
            }
            Self::Hollow => {
                if harmonic % 2 == 1 {
                    1.0 / n.powf(0.9 + morph)
                } else {
                    0.0
                }
            }
            Self::Wire => {
                let peak = 4.0 + 12.0 * morph;
                0.65 / n + 0.75 * (-((n - peak) / 1.5).powi(2)).exp()
            }
            Self::Air => {
                let tilt = 1.1 + 1.7 * (1.0 - morph);
                (1.0 + (n * 1.7).cos() * 0.35) / n.powf(tilt)
            }
            Self::Organ => match harmonic {
                1 => 1.0,
                2 => 0.65,
                3 => 0.18 + 0.24 * morph,
                4 => 0.35,
                6 => 0.16 + 0.16 * morph,
                8 | 9 => 0.18 * morph,
                _ => 0.0,
            },
            // Warm vintage analog sawtooth morphing from mellow rolled-off to full bright saw.
            Self::AnalogSaw => {
                let roll = 1.45 - 0.52 * morph;
                let warmth = if harmonic == 2 { 1.18 } else { 1.0 };
                warmth / n.powf(roll)
            }
            // Variable duty-cycle pulse wave (50% square morphing smoothly toward 10% thin pulse).
            Self::PulsePwm => {
                let duty = 0.5 - 0.38 * morph;
                let lobe = (std::f64::consts::PI * n * duty).sin().abs();
                lobe / n.powf(0.95)
            }
            // DX-style metallic FM bell harmonic cluster with morphing upper overtones.
            Self::FmBell => match harmonic {
                1 => 1.0,
                2 => 0.25 * (1.0 - 0.5 * morph),
                3 => 0.42 + 0.32 * morph,
                4 => 0.12 + 0.25 * morph,
                6 => 0.28 * morph,
                7 => 0.36 + 0.28 * morph,
                9 => 0.22 * morph,
                11 => 0.18 * morph,
                14 => 0.14 * morph,
                _ => 0.0,
            },
            // Resonant TB-303-inspired squelchy saw-square hybrid with moving formant peak.
            Self::AcidSquelch => {
                let base = if harmonic % 2 == 1 { 1.0 / n } else { 0.45 / n };
                let peak = 2.0 + 10.0 * morph;
                base + 0.55 * (-((n - peak) / 1.4).powi(2)).exp()
            }
            // Acoustic piano string spectrum with hammer-position comb nodes and bright-to-warm morph.
            Self::PianoHammer => {
                let strike = (std::f64::consts::PI * n / 7.2).sin().abs().max(0.15);
                let decay = 1.85 - 0.72 * morph;
                strike / n.powf(decay)
            }
            // Electric piano (Rhodes/Wurlitzer) fundamental + bell-like tine overtones (2, 3, 7, 11).
            Self::ElectricTine => match harmonic {
                1 => 1.0,
                2 => 0.32 + 0.18 * morph,
                3 => 0.14 + 0.22 * morph,
                4 => 0.08 * morph,
                6 => 0.12 * morph,
                7 => 0.06 + 0.30 * morph,
                11 => 0.14 * morph,
                _ => 0.0,
            },
            // Bowed string body with rich odd/even upper partials and resonant wood formants.
            Self::BowedString => {
                let wood = 1.0
                    + 0.45 * (-((n - 3.5) / 1.6).powi(2)).exp()
                    + 0.35 * (-((n - 9.0) / 2.2).powi(2)).exp();
                let bow = 1.25 - 0.35 * morph;
                wood / n.powf(bow)
            }
            // Free-reed accordion / harmonium spectrum with strong nasal mid-order odd+even reeds.
            Self::AccordionReed => {
                let reed = 1.0 + 0.6 * (-((n - (4.0 + 4.0 * morph)) / 2.0).powi(2)).exp();
                let parity = if harmonic % 2 == 1 { 1.0 } else { 0.62 };
                (parity * reed) / n.powf(1.15 - 0.25 * morph)
            }
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Legacy => "Legacy",
            Self::Round => "Round",
            Self::Brass => "Brass",
            Self::Reed => "Reed",
            Self::Glass => "Glass",
            Self::Vox => "Vox",
            Self::Hollow => "Hollow",
            Self::Wire => "Wire",
            Self::Air => "Air",
            Self::Organ => "Organ",
            Self::AnalogSaw => "AnalogSaw",
            Self::PulsePwm => "PulsePwm",
            Self::FmBell => "FmBell",
            Self::AcidSquelch => "AcidSquelch",
            Self::PianoHammer => "PianoHammer",
            Self::ElectricTine => "ElectricTine",
            Self::BowedString => "BowedString",
            Self::AccordionReed => "AccordionReed",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Legacy" => Some(Self::Legacy),
            "Round" => Some(Self::Round),
            "Brass" => Some(Self::Brass),
            "Reed" => Some(Self::Reed),
            "Glass" => Some(Self::Glass),
            "Vox" => Some(Self::Vox),
            "Hollow" => Some(Self::Hollow),
            "Wire" => Some(Self::Wire),
            "Air" => Some(Self::Air),
            "Organ" => Some(Self::Organ),
            "AnalogSaw" => Some(Self::AnalogSaw),
            "PulsePwm" => Some(Self::PulsePwm),
            "FmBell" => Some(Self::FmBell),
            "AcidSquelch" => Some(Self::AcidSquelch),
            "PianoHammer" => Some(Self::PianoHammer),
            "ElectricTine" => Some(Self::ElectricTine),
            "BowedString" => Some(Self::BowedString),
            "AccordionReed" => Some(Self::AccordionReed),
            _ => None,
        }
    }

    /// Lazily builds and caches this wavetable once per process, sharing immutable
    /// mip-mapped frames across all presets and plugin instances.
    pub fn cached(self) -> Wavetable {
        use std::collections::BTreeMap;
        use std::sync::RwLock;
        static CACHE: OnceLock<RwLock<BTreeMap<TableShape, Wavetable>>> = OnceLock::new();
        let lock = CACHE.get_or_init(|| RwLock::new(BTreeMap::new()));
        if let Ok(guard) = lock.read()
            && let Some(table) = guard.get(&self)
        {
            return table.clone();
        }
        let built = self.build();
        if let Ok(mut guard) = lock.write() {
            guard.entry(self).or_insert_with(|| built.clone()).clone()
        } else {
            built
        }
    }

    /// Generate periodic frames outside the audio callback. Each frame has a
    /// different harmonic balance so scanning changes the actual spectrum.
    pub fn build(self) -> Wavetable {
        if self == Self::Legacy {
            return crate::synth::factory_table();
        }
        static SINE: OnceLock<[f64; TABLE_SIZE]> = OnceLock::new();
        let sine = SINE
            .get_or_init(|| std::array::from_fn(|i| (TAU * i as f64 / TABLE_SIZE as f64).sin()));
        let frames: Vec<Vec<f32>> = (0..8)
            .map(|frame| {
                let morph = frame as f64 / 7.0;
                let amplitudes: [f64; 40] = std::array::from_fn(|h| self.amplitude(h + 1, morph));
                let mut samples: Vec<f32> = (0..TABLE_SIZE)
                    .map(|i| {
                        amplitudes
                            .iter()
                            .enumerate()
                            .map(|(h, amplitude)| amplitude * sine[(i * (h + 1)) % TABLE_SIZE])
                            .sum::<f64>() as f32
                    })
                    .collect();
                let peak = samples.iter().fold(0.0_f32, |peak, v| peak.max(v.abs()));
                if peak > 0.0 {
                    for v in &mut samples {
                        *v *= 0.95 / peak;
                    }
                }
                samples
            })
            .collect();
        Wavetable::from_frames(&frames.iter().map(Vec::as_slice).collect::<Vec<_>>())
            .expect("factory frames are finite and bounded")
    }
}
