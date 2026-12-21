// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Original factory sounds and their deterministic, shared wavetable resources.
//! Values below use native parameter units. Missing values reset to their defaults.

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::TAU;
use std::sync::OnceLock;

use dsp::wavetable::{Wavetable, TABLE_SIZE};
use nih_plug::prelude::Params;

use crate::params::WaveParams;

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
}

impl TableShape {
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
                let parity = if harmonic % 2 == 1 { 1.0 } else { 0.12 + 0.6 * morph };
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
                (-((n - peak) / 2.0).powi(2)).exp() / n.sqrt() + if harmonic == 1 { 0.45 } else { 0.0 }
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
        }
    }

    /// Generate periodic frames outside the audio callback. Each frame has a
    /// different harmonic balance so scanning changes the actual spectrum.
    pub fn build(self) -> Wavetable {
        if self == Self::Legacy {
            return crate::synth::factory_table();
        }
        static SINE: OnceLock<[f64; TABLE_SIZE]> = OnceLock::new();
        let sine = SINE.get_or_init(|| std::array::from_fn(|i| (TAU * i as f64 / TABLE_SIZE as f64).sin()));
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

pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub tags: &'static [&'static str],
    pub tables: [TableShape; 3],
    pub values: &'static [(&'static str, f32)],
}

macro_rules! preset {
    ($number:literal, $name:literal, $category:literal, [$($tag:literal),*],
     [$a:ident, $b:ident, $c:ident], $values:expr) => {
        Preset {
            id: concat!("b2f7ee56-8216-4a7d-9bf0-0000000000", $number),
            name: $name,
            category: $category,
            tags: &[$($tag),*],
            tables: [TableShape::$a, TableShape::$b, TableShape::$c],
            values: $values,
        }
    };
}

pub const FACTORY: &[Preset] = &[
    preset!("01", "Init", "Utility", ["init"], [Round, Reed, Glass], &[]),
    preset!(
        "02",
        "Deep Bass",
        "Bass",
        ["warm", "mono"],
        [Legacy, Legacy, Legacy],
        &[
            ("position", 0.68),
            ("sub", 0.65),
            ("filter-mode", 1.0),
            ("cutoff", 620.0),
            ("resonance", 1.3),
            ("voice-mode", 1.0),
            ("glide", 0.055),
            ("attack", 0.004),
            ("decay", 0.24),
            ("sustain", 0.58),
            ("release", 0.12),
            ("level", 0.16),
        ]
    ),
    preset!(
        "03",
        "Glass Pluck",
        "Plucks",
        ["glass", "echo"],
        [Legacy, Reed, Glass],
        &[
            ("position", 0.16),
            ("mod-mode", 1.0),
            ("mod-ratio", 2.0),
            ("mod-depth", 0.19),
            ("attack", 0.002),
            ("decay", 0.22),
            ("sustain", 0.08),
            ("release", 0.18),
            ("fx_delay-mix", 0.26),
            ("fx_delay-time", 0.375),
            ("fx_delay-feedback", 0.38),
            ("fx_delay-mode", 1.0),
            ("oversampling", 1.0),
        ]
    ),
    preset!(
        "04",
        "Drifting Pad",
        "Pads",
        ["wide", "slow"],
        [Legacy, Legacy, Legacy],
        &[
            ("position", 0.42),
            ("voices", 4.0),
            ("detune", 17.0),
            ("spread", 0.9),
            ("attack", 0.8),
            ("decay", 1.2),
            ("sustain", 0.82),
            ("release", 1.5),
            ("filter-mode", 1.0),
            ("cutoff", 4100.0),
            ("resonance", 0.8),
            ("level", 0.12),
            ("fx_chorus-mix", 0.38),
            ("fx_chorus-rate", 0.38),
            ("fx_chorus-depth", 0.72),
            ("lfo1_wave", 0.0),
            ("lfo1_rate", 0.3),
            ("route1_source", 1.0),
            ("route1_target", 1.0),
            ("route1_amount", 0.24),
        ]
    ),
    preset!(
        "05",
        "Bright Lead",
        "Leads",
        ["bright", "legato"],
        [Legacy, Legacy, Legacy],
        &[
            ("position", 0.91),
            ("voices", 3.0),
            ("detune", 9.0),
            ("spread", 0.65),
            ("filter-mode", 1.0),
            ("cutoff", 5800.0),
            ("resonance", 1.1),
            ("voice-mode", 2.0),
            ("glide", 0.085),
            ("attack", 0.008),
            ("release", 0.18),
            ("level", 0.12),
            ("fx_delay-mix", 0.18),
            ("fx_delay-time", 0.25),
            ("fx_delay-feedback", 0.3),
            ("oversampling", 1.0),
        ]
    ),
    preset!(
        "06",
        "Ember Sub",
        "Bass",
        ["sub", "warm"],
        [Round, Hollow, Legacy],
        &[
            ("position", 0.14),
            ("sub", 0.75),
            ("filter-mode", 1.0),
            ("cutoff", 430.0),
            ("resonance", 0.9),
            ("voice-mode", 1.0),
            ("attack", 0.003),
            ("decay", 0.15),
            ("sustain", 0.65),
            ("release", 0.11),
            ("level", 0.16),
            ("oa_pan", -0.05),
            ("sub_shape", 1.0),
            ("fx_compressor-mix", 0.45),
            ("fx_compressor-threshold", -17.0),
        ]
    ),
    preset!(
        "07",
        "Glass Wire Bass",
        "Bass",
        ["metallic", "mono"],
        [Wire, Round, Legacy],
        &[
            ("position", 0.62),
            ("sub", 0.25),
            ("filter-mode", 1.0),
            ("cutoff", 1850.0),
            ("resonance", 1.7),
            ("voice-mode", 1.0),
            ("attack", 0.002),
            ("decay", 0.2),
            ("sustain", 0.48),
            ("release", 0.15),
            ("ob_on", 1.0),
            ("ob_oct", -1.0),
            ("ob_lvl", 0.16),
            ("level", 0.14),
            ("fx_distortion-mix", 0.22),
            ("fx_distortion-drive", 5.0),
            ("fx_eq-mix", 1.0),
            ("fx_eq-high", 2.0),
        ]
    ),
    preset!(
        "08",
        "Pulse Drive",
        "Bass",
        ["pulse", "moving"],
        [Reed, Brass, Legacy],
        &[
            ("position", 0.78),
            ("filter-mode", 2.0),
            ("cutoff", 950.0),
            ("resonance", 2.0),
            ("voice-mode", 1.0),
            ("attack", 0.002),
            ("decay", 0.32),
            ("sustain", 0.5),
            ("release", 0.09),
            ("lfo1_wave", 3.0),
            ("lfo1_rate", 4.0),
            ("route1_source", 1.0),
            ("route1_target", 5.0),
            ("route1_amount", 0.26),
            ("level", 0.13),
            ("f2_mode", 2.0),
            ("f2_cutoff", 540.0),
            ("f2_resonance", 1.1),
            ("routing_mode", 1.0),
            ("routing_oa", 3.0),
        ]
    ),
    preset!(
        "09",
        "Hollow Motor",
        "Bass",
        ["hollow", "motion"],
        [Hollow, Wire, Legacy],
        &[
            ("position", 0.4),
            ("sub", 0.34),
            ("filter-mode", 1.0),
            ("cutoff", 1200.0),
            ("resonance", 1.2),
            ("voice-mode", 2.0),
            ("glide", 0.035),
            ("attack", 0.003),
            ("decay", 0.12),
            ("sustain", 0.8),
            ("release", 0.12),
            ("ob_on", 1.0),
            ("ob_oct", -1.0),
            ("ob_lvl", 0.12),
            ("level", 0.14),
            ("fx_compressor-mix", 0.7),
            ("fx_compressor-ratio", 3.0),
            ("fx_distortion-mix", 0.16),
            ("fx_distortion-drive", 3.0),
        ]
    ),
    preset!(
        "10",
        "Copper Ribbon",
        "Leads",
        ["brassy", "wide"],
        [Brass, Reed, Legacy],
        &[
            ("position", 0.72),
            ("voices", 3.0),
            ("detune", 11.0),
            ("spread", 0.74),
            ("filter-mode", 1.0),
            ("cutoff", 3800.0),
            ("resonance", 1.1),
            ("voice-mode", 2.0),
            ("glide", 0.07),
            ("attack", 0.012),
            ("release", 0.2),
            ("ob_on", 1.0),
            ("ob_semi", 7.0),
            ("ob_lvl", 0.12),
            ("ob_pan", 0.35),
            ("level", 0.12),
            ("oc_on", 1.0),
            ("oc_oct", -1.0),
            ("oc_lvl", 0.07),
            ("oc_pan", -0.35),
            ("fx_reverb-mix", 0.16),
        ]
    ),
    preset!(
        "11",
        "Skyline Pulse",
        "Leads",
        ["pulse", "echo"],
        [Hollow, Air, Legacy],
        &[
            ("position", 0.85),
            ("voices", 2.0),
            ("detune", 8.0),
            ("spread", 0.7),
            ("filter-mode", 1.0),
            ("cutoff", 6400.0),
            ("resonance", 0.9),
            ("attack", 0.008),
            ("release", 0.22),
            ("fx_delay-mix", 0.26),
            ("fx_delay-time", 0.3),
            ("fx_delay-feedback", 0.37),
            ("fx_delay-mode", 1.0),
            ("level", 0.13),
            ("fx_phaser-mix", 0.24),
            ("fx_phaser-rate", 0.8),
            ("fx_phaser-depth", 0.55),
            ("fx_reverb-mix", 0.12),
        ]
    ),
    preset!(
        "12",
        "Velvet Glide",
        "Leads",
        ["soft", "legato"],
        [Round, Glass, Legacy],
        &[
            ("position", 0.28),
            ("voices", 2.0),
            ("detune", 6.0),
            ("spread", 0.55),
            ("filter-mode", 1.0),
            ("cutoff", 2400.0),
            ("resonance", 0.85),
            ("voice-mode", 2.0),
            ("glide", 0.12),
            ("attack", 0.02),
            ("release", 0.24),
            ("lfo1_rate", 5.2),
            ("route1_source", 1.0),
            ("route1_target", 2.0),
            ("route1_amount", 0.012),
            ("level", 0.17),
            ("macro1", 0.7),
            ("route5_source", 11.0),
            ("route5_target", 10.0),
            ("route5_amount", 0.12),
        ]
    ),
    preset!(
        "13",
        "Phase Lantern",
        "Leads",
        ["digital", "bright"],
        [Glass, Wire, Legacy],
        &[
            ("position", 0.54),
            ("mod-mode", 2.0),
            ("mod-ratio", 1.5),
            ("mod-depth", 0.23),
            ("attack", 0.006),
            ("decay", 0.35),
            ("sustain", 0.7),
            ("release", 0.24),
            ("ob_on", 1.0),
            ("ob_oct", 1.0),
            ("ob_lvl", 0.075),
            ("ob_pan", -0.4),
            ("oversampling", 1.0),
            ("level", 0.13),
            ("warp2-mode", 2.0),
            ("warp2-amount", 0.16),
            ("fx_order", 120.0),
            ("fx_phaser-mix", 0.2),
        ]
    ),
    preset!(
        "14",
        "Felt Circuit",
        "Keys",
        ["soft", "keys"],
        [Round, Organ, Legacy],
        &[
            ("position", 0.38),
            ("attack", 0.004),
            ("decay", 0.4),
            ("sustain", 0.22),
            ("release", 0.34),
            ("filter-mode", 1.0),
            ("cutoff", 3300.0),
            ("resonance", 0.75),
            ("ob_on", 1.0),
            ("ob_oct", 1.0),
            ("ob_lvl", 0.075),
            ("ob_pan", 0.3),
            ("level", 0.16),
            ("env2_attack", 0.003),
            ("env2_decay", 0.3),
            ("env2_sustain", 0.2),
            ("route5_source", 8.0),
            ("route5_target", 33.0),
            ("route5_amount", 0.13),
            ("f2_mode", 1.0),
            ("f2_cutoff", 6200.0),
        ]
    ),
    preset!(
        "15",
        "Bell Alloy",
        "Keys",
        ["bell", "metallic"],
        [Glass, Wire, Legacy],
        &[
            ("position", 0.68),
            ("mod-mode", 3.0),
            ("mod-ratio", 3.0),
            ("mod-depth", 0.4),
            ("attack", 0.002),
            ("decay", 0.8),
            ("sustain", 0.06),
            ("release", 0.6),
            ("ob_on", 1.0),
            ("ob_semi", 12.0),
            ("ob_lvl", 0.06),
            ("ob_pan", -0.4),
            ("oversampling", 1.0),
            ("level", 0.15),
            ("fx_reverb-mix", 0.28),
            ("fx_reverb-size", 0.72),
            ("fx_reverb-damping", 0.5),
        ]
    ),
    preset!(
        "16",
        "Reed Organ",
        "Keys",
        ["organ", "reed"],
        [Organ, Reed, Legacy],
        &[
            ("position", 0.5),
            ("attack", 0.012),
            ("decay", 0.07),
            ("sustain", 0.9),
            ("release", 0.08),
            ("ob_on", 1.0),
            ("ob_oct", 1.0),
            ("ob_lvl", 0.09),
            ("ob_pan", 0.2),
            ("fx_chorus-mix", 0.18),
            ("fx_chorus-rate", 0.9),
            ("fx_chorus-depth", 0.4),
            ("level", 0.15),
            ("oc_on", 1.0),
            ("oc_oct", 2.0),
            ("oc_lvl", 0.05),
            ("oc_pan", -0.3),
            ("fx_compressor-mix", 0.55),
        ]
    ),
    preset!(
        "17",
        "Quartz Keys",
        "Keys",
        ["bright", "stereo"],
        [Wire, Glass, Legacy],
        &[
            ("position", 0.32),
            ("attack", 0.003),
            ("decay", 0.5),
            ("sustain", 0.16),
            ("release", 0.4),
            ("filter-mode", 1.0),
            ("cutoff", 8200.0),
            ("resonance", 0.8),
            ("fx_delay-mix", 0.16),
            ("fx_delay-time", 0.19),
            ("fx_delay-feedback", 0.28),
            ("fx_delay-mode", 1.0),
            ("level", 0.15),
            ("fx_eq-mix", 1.0),
            ("fx_eq-high", 3.0),
            ("fx_eq-mid", -1.5),
        ]
    ),
    preset!(
        "18",
        "Dust Halo",
        "Pads",
        ["wide", "warm"],
        [Air, Round, Organ],
        &[
            ("position", 0.38),
            ("voices", 4.0),
            ("detune", 19.0),
            ("spread", 0.9),
            ("attack", 0.65),
            ("decay", 1.1),
            ("sustain", 0.78),
            ("release", 1.8),
            ("filter-mode", 1.0),
            ("cutoff", 4600.0),
            ("resonance", 0.8),
            ("ob_on", 1.0),
            ("ob_lvl", 0.09),
            ("ob_pan", 0.55),
            ("ob_fine", 7.0),
            ("fx_chorus-mix", 0.32),
            ("fx_chorus-rate", 0.4),
            ("level", 0.1),
            ("oc_on", 1.0),
            ("oc_lvl", 0.04),
            ("oc_pan", -0.5),
            ("fx_reverb-mix", 0.25),
            ("fx_reverb-size", 0.8),
        ]
    ),
    preset!(
        "19",
        "Luminous Drift",
        "Pads",
        ["evolving", "glass"],
        [Glass, Air, Round],
        &[
            ("position", 0.25),
            ("voices", 3.0),
            ("detune", 13.0),
            ("spread", 0.85),
            ("attack", 1.2),
            ("decay", 1.8),
            ("sustain", 0.8),
            ("release", 2.1),
            ("ob_on", 1.0),
            ("ob_oct", 1.0),
            ("ob_lvl", 0.08),
            ("ob_pan", -0.55),
            ("lfo1_rate", 0.22),
            ("route1_source", 1.0),
            ("route1_target", 1.0),
            ("route1_amount", 0.38),
            ("fx_chorus-mix", 0.26),
            ("level", 0.1),
            ("lfo3_rate", 0.13),
            ("route5_source", 5.0),
            ("route5_target", 15.0),
            ("route5_amount", 0.3),
            ("ob_follow", 0.0),
            ("ob_pos", 0.56),
            ("fx_reverb-mix", 0.3),
        ]
    ),
    preset!(
        "20",
        "Deep Aurora",
        "Pads",
        ["dark", "wide"],
        [Vox, Hollow, Air],
        &[
            ("position", 0.58),
            ("voices", 4.0),
            ("detune", 15.0),
            ("spread", 0.93),
            ("attack", 0.95),
            ("decay", 1.5),
            ("sustain", 0.72),
            ("release", 2.5),
            ("filter-mode", 1.0),
            ("cutoff", 2500.0),
            ("resonance", 0.95),
            ("ob_on", 1.0),
            ("ob_oct", -1.0),
            ("ob_lvl", 0.1),
            ("ob_pan", -0.4),
            ("fx_chorus-mix", 0.35),
            ("level", 0.1),
            ("f2_mode", 2.0),
            ("f2_cutoff", 740.0),
            ("f2_resonance", 1.3),
            ("routing_mode", 1.0),
            ("routing_ob", 1.0),
            ("fx_reverb-mix", 0.22),
        ]
    ),
    preset!(
        "21",
        "Slow Tide",
        "Pads",
        ["slow", "motion"],
        [Reed, Vox, Round],
        &[
            ("position", 0.48),
            ("voices", 3.0),
            ("detune", 12.0),
            ("spread", 0.8),
            ("attack", 1.5),
            ("decay", 1.2),
            ("sustain", 0.88),
            ("release", 2.8),
            ("lfo1_wave", 1.0),
            ("lfo1_rate", 0.16),
            ("route1_source", 1.0),
            ("route1_target", 5.0),
            ("route1_amount", 0.22),
            ("filter-mode", 1.0),
            ("cutoff", 3200.0),
            ("level", 0.11),
            ("macro2", 0.5),
            ("route5_source", 12.0),
            ("route5_target", 33.0),
            ("route5_amount", 0.2),
            ("f2_mode", 1.0),
            ("f2_cutoff", 4800.0),
        ]
    ),
    preset!(
        "22",
        "Needle String",
        "Plucks",
        ["short", "string"],
        [Wire, Hollow, Legacy],
        &[
            ("position", 0.72),
            ("attack", 0.001),
            ("decay", 0.13),
            ("sustain", 0.05),
            ("release", 0.14),
            ("filter-mode", 1.0),
            ("cutoff", 5500.0),
            ("resonance", 1.4),
            ("fx_delay-mix", 0.18),
            ("fx_delay-time", 0.24),
            ("fx_delay-feedback", 0.3),
            ("level", 0.17),
            ("env2_attack", 0.002),
            ("env2_decay", 0.18),
            ("env2_sustain", 0.0),
            ("route5_source", 8.0),
            ("route5_target", 5.0),
            ("route5_amount", 0.32),
        ]
    ),
    preset!(
        "23",
        "Marble Echo",
        "Plucks",
        ["echo", "glass"],
        [Glass, Round, Legacy],
        &[
            ("position", 0.62),
            ("attack", 0.002),
            ("decay", 0.21),
            ("sustain", 0.03),
            ("release", 0.23),
            ("ob_on", 1.0),
            ("ob_oct", 1.0),
            ("ob_lvl", 0.07),
            ("ob_pan", 0.48),
            ("fx_delay-mix", 0.35),
            ("fx_delay-time", 0.33),
            ("fx_delay-feedback", 0.42),
            ("fx_delay-mode", 1.0),
            ("level", 0.16),
            ("fx_reverb-mix", 0.18),
            ("fx_reverb-size", 0.58),
            ("fx_order", 120.0),
        ]
    ),
    preset!(
        "24",
        "Tine Spark",
        "Plucks",
        ["bright", "metal"],
        [Organ, Glass, Legacy],
        &[
            ("position", 0.55),
            ("mod-mode", 3.0),
            ("mod-ratio", 2.0),
            ("mod-depth", 0.25),
            ("attack", 0.001),
            ("decay", 0.18),
            ("sustain", 0.09),
            ("release", 0.19),
            ("filter-mode", 1.0),
            ("cutoff", 9200.0),
            ("resonance", 0.8),
            ("level", 0.16),
            ("fx_compressor-mix", 0.5),
            ("fx_compressor-threshold", -20.0),
            ("fx_compressor-ratio", 2.5),
        ]
    ),
    preset!(
        "25",
        "Coil Pluck",
        "Plucks",
        ["hollow", "short"],
        [Hollow, Reed, Legacy],
        &[
            ("position", 0.75),
            ("attack", 0.002),
            ("decay", 0.11),
            ("sustain", 0.06),
            ("release", 0.1),
            ("filter-mode", 2.0),
            ("cutoff", 1600.0),
            ("resonance", 2.0),
            ("fx_delay-mix", 0.21),
            ("fx_delay-time", 0.16),
            ("fx_delay-feedback", 0.3),
            ("level", 0.16),
            ("fx_distortion-mix", 0.18),
            ("fx_distortion-drive", 3.0),
        ]
    ),
    preset!(
        "26",
        "Wind Static",
        "Textures",
        ["airy", "motion"],
        [Air, Vox, Wire],
        &[
            ("position", 0.7),
            ("noise", 0.16),
            ("attack", 0.6),
            ("decay", 1.0),
            ("sustain", 0.65),
            ("release", 1.6),
            ("filter-mode", 3.0),
            ("cutoff", 1300.0),
            ("resonance", 1.1),
            ("lfo1_rate", 0.4),
            ("route1_source", 1.0),
            ("route1_target", 5.0),
            ("route1_amount", 0.32),
            ("level", 0.12),
            ("lfo4_rate", 0.16),
            ("route5_source", 6.0),
            ("route5_target", 38.0),
            ("route5_amount", 0.35),
            ("noise_pan", 0.25),
        ]
    ),
    preset!(
        "27",
        "Crystal Grain",
        "Textures",
        ["metallic", "stereo"],
        [Wire, Glass, Round],
        &[
            ("position", 0.48),
            ("mod-mode", 2.0),
            ("mod-ratio", 3.0),
            ("mod-depth", 0.35),
            ("attack", 0.18),
            ("decay", 0.6),
            ("sustain", 0.62),
            ("release", 0.9),
            ("ob_on", 1.0),
            ("ob_semi", 7.0),
            ("ob_fine", -13.0),
            ("ob_lvl", 0.08),
            ("ob_pan", 0.55),
            ("fx_delay-mix", 0.22),
            ("fx_delay-time", 0.41),
            ("level", 0.11),
            ("oc_on", 1.0),
            ("oc_semi", 12.0),
            ("oc_lvl", 0.035),
            ("oc_pan", -0.45),
            ("fx_phaser-mix", 0.25),
            ("fx_phaser-rate", 0.4),
        ]
    ),
    preset!(
        "28",
        "Circuit Bloom",
        "Textures",
        ["evolving", "digital"],
        [Vox, Brass, Hollow],
        &[
            ("position", 0.38),
            ("attack", 0.35),
            ("decay", 0.8),
            ("sustain", 0.67),
            ("release", 1.1),
            ("filter-mode", 2.0),
            ("cutoff", 2900.0),
            ("resonance", 2.1),
            ("lfo1_wave", 1.0),
            ("lfo1_rate", 0.38),
            ("route1_source", 1.0),
            ("route1_target", 1.0),
            ("route1_amount", 0.42),
            ("level", 0.13),
            ("macro1", 0.6),
            ("route5_source", 11.0),
            ("route5_target", 5.0),
            ("route5_amount", 0.26),
            ("fx_reverb-mix", 0.2),
        ]
    ),
    preset!(
        "29",
        "Shadow Chorus",
        "Textures",
        ["dark", "wide"],
        [Reed, Air, Organ],
        &[
            ("position", 0.68),
            ("voices", 3.0),
            ("detune", 22.0),
            ("spread", 0.9),
            ("attack", 0.48),
            ("decay", 0.9),
            ("sustain", 0.74),
            ("release", 1.7),
            ("filter-mode", 1.0),
            ("cutoff", 1950.0),
            ("resonance", 1.2),
            ("ob_on", 1.0),
            ("ob_oct", -1.0),
            ("ob_lvl", 0.12),
            ("ob_pan", -0.5),
            ("fx_chorus-mix", 0.4),
            ("fx_chorus-rate", 0.45),
            ("level", 0.1),
            ("oc_on", 1.0),
            ("oc_semi", 7.0),
            ("oc_lvl", 0.045),
            ("oc_pan", 0.5),
            ("fx_phaser-mix", 0.2),
            ("fx_reverb-mix", 0.2),
        ]
    ),
];

impl Preset {
    /// Resolve native values through the host parameter ranges. Every parameter
    /// is included so loading a sound also clears edits from the previous one.
    pub fn edits(&self, params: &WaveParams) -> Result<Vec<(String, f32)>, String> {
        let map = params.param_map();
        let mut values: HashMap<&str, f32> = self.values.iter().copied().collect();
        if values.len() != self.values.len() {
            return Err(format!("{} contains duplicate parameters", self.name));
        }
        // Init must match a fresh instance, including the legacy table and
        // linked oscillators. Other presets use slots 1–3 independently.
        if self.id != FACTORY[0].id {
            values.insert("oa_table", 1.0);
            values.insert("ob_table", 2.0);
            values.insert("oc_table", 3.0);
            values.insert("ob_follow-table", 0.0);
            values.insert("oc_follow-table", 0.0);
        }
        let mut edits = Vec::with_capacity(map.len());
        for (id, param, _) in map {
            let plain = values.remove(id.as_str());
            // SAFETY: param pointers are owned by the borrowed params object.
            let norm = unsafe {
                match plain {
                    Some(value) => {
                        if !value.is_finite() {
                            return Err(format!("{}: non-finite value for {id}", self.name));
                        }
                        let norm = param.preview_normalized(value);
                        let restored = param.preview_plain(norm);
                        if !norm.is_finite()
                            || !(0.0..=1.0).contains(&norm)
                            || (restored - value).abs() > 0.001 * value.abs().max(1.0)
                        {
                            return Err(format!("{}: out-of-range value {value} for {id}", self.name));
                        }
                        norm
                    }
                    None => param.default_normalized_value(),
                }
            };
            edits.push((id, norm));
        }
        if let Some(id) = values.keys().next() {
            return Err(format!("{}: unknown parameter {id}", self.name));
        }
        Ok(edits)
    }

    /// Build the four-slot publication bank on the calling, non-audio thread.
    pub fn tables(&self) -> [Wavetable; 4] {
        let [a, b, c] = self.tables;
        [TableShape::Legacy.build(), a.build(), b.build(), c.build()]
    }
}

const FACTORY_ID: &str = "5b57924e-f396-4da4-a5de-a54d27dc601a";
const CATEGORIES: &[&str] = &["Utility", "Bass", "Leads", "Keys", "Pads", "Plucks", "Textures"];

/// The factory catalog uses the same bounded format and resource deduplication
/// as imported banks. The identities are fixed across installations.
pub fn factory_bank() -> crate::hzum::Container {
    static BANK: OnceLock<crate::hzum::Container> = OnceLock::new();
    BANK.get_or_init(build_factory_bank).clone()
}

fn build_factory_bank() -> crate::hzum::Container {
    use crate::hzum::{Category, Container, ContainerMeta, OscillatorSlot, Preset as HzumPreset, PresetMeta, WaveRegistry};
    let params = WaveParams::default();
    let registry = WaveRegistry::new(&params);
    let mut bank = Container::new(
        FACTORY_ID.into(),
        ContainerMeta {
            name: "Hazeum Factory".into(),
            author: "Haze".into(),
            description: "Original Hazeum sounds".into(),
            app_version: env!("CARGO_PKG_VERSION").into(),
            ..Default::default()
        },
    );
    for (i, name) in CATEGORIES.iter().enumerate() {
        bank.categories.push(Category {
            id: format!("e969de2e-85b8-48b2-b199-0000000000{:02}", i + 1),
            name: (*name).into(),
            order: i as u32,
            ..Default::default()
        });
    }
    let mut tables: BTreeMap<TableShape, Wavetable> = BTreeMap::new();
    for factory in FACTORY {
        let category = bank.categories.iter().find(|c| c.name == factory.category).expect("factory category exists");
        let mut preset = HzumPreset::new(
            factory.id.into(),
            FACTORY_ID.into(),
            PresetMeta {
                name: factory.name.into(),
                author: "Haze".into(),
                category_path: vec![factory.category.into()],
                tags: factory.tags.iter().map(|tag| (*tag).into()).collect(),
                ..Default::default()
            },
        );
        preset.category_id = Some(category.id.clone());
        preset.params = factory
            .edits(&params)
            .expect("factory values match the host parameter ranges")
            .into_iter()
            .map(|(id, value)| {
                let value = registry.from_normalized(&id, value).expect("valid factory parameter");
                (id, value)
            })
            .collect();
        for (slot, shape) in [OscillatorSlot::A, OscillatorSlot::B, OscillatorSlot::C].into_iter().zip(factory.tables) {
            let table = tables.entry(shape).or_insert_with(|| shape.build());
            preset.set_wavetable(slot, table, &mut bank.resources).expect("valid factory wavetable");
        }
        preset.content_hash = preset.computed_hash().expect("valid factory preset");
        bank.presets.push(preset);
    }
    bank
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn factory_values_and_ids_are_valid() {
        let params = WaveParams::default();
        let (mut ids, mut names) = (HashSet::new(), HashSet::new());
        for preset in FACTORY {
            assert!(crate::hzum::valid_id(preset.id), "{}", preset.name);
            assert!(ids.insert(preset.id), "duplicate {}", preset.id);
            assert!(names.insert(preset.name), "duplicate {}", preset.name);
            assert!(CATEGORIES.contains(&preset.category), "{}", preset.name);
            let edits = preset.edits(&params).unwrap_or_else(|e| panic!("{e}"));
            assert!(edits.iter().all(|(_, value)| value.is_finite() && (0.0..=1.0).contains(value)));
            assert_eq!(edits.len(), params.param_map().len());
            let edits: HashMap<_, _> = edits.into_iter().collect();
            if preset.id == FACTORY[0].id {
                for (id, param, _) in params.param_map() {
                    // SAFETY: the parameter pointer belongs to `params`.
                    assert_eq!(edits[&id], unsafe { param.default_normalized_value() }, "{id}");
                }
            } else {
                assert_eq!(edits["ob_follow-table"], 0.0);
                assert_eq!(edits["oc_follow-table"], 0.0);
                assert!((edits["oa_table"] - 1.0 / 3.0).abs() < 1e-6);
                assert!((edits["ob_table"] - 2.0 / 3.0).abs() < 1e-6);
                assert_eq!(edits["oc_table"], 1.0);
            }
        }
    }

    #[test]
    fn factory_bank_roundtrips_with_shared_resources() {
        use crate::hzum::ParameterRegistry;

        let bank = factory_bank();
        assert_eq!(bank.presets.len(), FACTORY.len());
        assert!(bank.resources.len() < bank.presets.len());
        let params = WaveParams::default();
        let registry = crate::hzum::WaveRegistry::new(&params);
        for (factory, stored) in FACTORY.iter().zip(&bank.presets) {
            let expected: BTreeMap<_, _> = factory.edits(&params).unwrap().into_iter().collect();
            for (id, value) in &stored.params {
                let actual = registry.resolve(id, value).unwrap_or_else(|e| panic!("{id}: {e}"));
                assert!((actual - expected[id]).abs() < 1e-5, "{}: {id}", factory.name);
            }
        }
        let bytes = crate::hzum::encode(&bank).unwrap();
        let decoded = crate::hzum::decode(&bytes).unwrap();
        assert!(decoded.issues.is_empty(), "{:?}", decoded.issues);
        assert_eq!(decoded.presets.len(), FACTORY.len());
        assert_eq!(decoded.resources.len(), bank.resources.len());
        assert_eq!(crate::hzum::encode(&decoded.into_container().unwrap()).unwrap(), bytes);
    }

    #[test]
    fn init_restores_the_same_wavetables_as_a_fresh_instance() {
        use crate::hzum::{prepare_preset, OscillatorSlot, WaveRegistry};

        let params = WaveParams::default();
        let bank = factory_bank();
        let prepared = prepare_preset(&bank.presets[0], &bank.resources, &WaveRegistry::new(&params)).unwrap();
        let initial = params.table.snapshot_bank();
        for slot in [OscillatorSlot::A, OscillatorSlot::B, OscillatorSlot::C] {
            let restored = &prepared.tables[&slot];
            let default = initial.table(slot.bank_index()).unwrap();
            assert_eq!(restored.len(), default.len(), "{slot:?}");
            for frame in 0..default.len() {
                assert_eq!(restored.frame(frame), default.frame(frame), "{slot:?} frame {frame}");
            }
        }
    }

    #[test]
    fn original_shapes_have_distinct_frames_and_finite_samples() {
        for shape in [
            TableShape::Round,
            TableShape::Brass,
            TableShape::Reed,
            TableShape::Glass,
            TableShape::Vox,
            TableShape::Hollow,
            TableShape::Wire,
            TableShape::Air,
            TableShape::Organ,
        ] {
            let table = shape.build();
            let a = table.frame(0).unwrap();
            let b = table.frame(table.len() - 1).unwrap();
            assert!(a.iter().chain(b).all(|v| v.is_finite()));
            assert!(a.iter().any(|v| v.abs() > 0.5));
            assert!(a.iter().zip(b).any(|(a, b)| (a - b).abs() > 0.01), "{shape:?}");
        }
    }
}
