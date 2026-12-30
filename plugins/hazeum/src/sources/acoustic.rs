// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Procedural, license-clean, velocity-layered and key-mapped acoustic multisample
//! banks for Hazeum's hybrid synthesis engine. Banks are built lazily on demand
//! outside the audio thread and shared across all presets and plugin instances.

use std::f64::consts::TAU;
use std::sync::OnceLock;

use super::sample::{SampleBank, SampleZone, SampleZoneSpec};

const SAMPLE_RATE: f64 = 44_100.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AcousticInstrument {
    GrandPiano,
    ElectricPiano,
    Accordion,
    TonewheelOrgan,
    BowedStrings,
}

impl AcousticInstrument {
    pub const ALL: &'static [Self] = &[
        Self::GrandPiano,
        Self::ElectricPiano,
        Self::Accordion,
        Self::TonewheelOrgan,
        Self::BowedStrings,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::GrandPiano => "GrandPiano",
            Self::ElectricPiano => "ElectricPiano",
            Self::Accordion => "Accordion",
            Self::TonewheelOrgan => "TonewheelOrgan",
            Self::BowedStrings => "BowedStrings",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "GrandPiano" => Some(Self::GrandPiano),
            "ElectricPiano" => Some(Self::ElectricPiano),
            "Accordion" => Some(Self::Accordion),
            "TonewheelOrgan" => Some(Self::TonewheelOrgan),
            "BowedStrings" => Some(Self::BowedStrings),
            _ => None,
        }
    }

    /// Returns a cheaply cloned `SampleBank` sharing immutable `Arc<[f32]>` PCM
    /// across all presets and plugin instances. Must only be called off the audio thread.
    pub fn cached_bank(self) -> SampleBank {
        match self {
            Self::GrandPiano => {
                static BANK: OnceLock<SampleBank> = OnceLock::new();
                BANK.get_or_init(build_grand_piano).clone()
            }
            Self::ElectricPiano => {
                static BANK: OnceLock<SampleBank> = OnceLock::new();
                BANK.get_or_init(build_electric_piano).clone()
            }
            Self::Accordion => {
                static BANK: OnceLock<SampleBank> = OnceLock::new();
                BANK.get_or_init(build_accordion).clone()
            }
            Self::TonewheelOrgan => {
                static BANK: OnceLock<SampleBank> = OnceLock::new();
                BANK.get_or_init(build_tonewheel_organ).clone()
            }
            Self::BowedStrings => {
                static BANK: OnceLock<SampleBank> = OnceLock::new();
                BANK.get_or_init(build_bowed_strings).clone()
            }
        }
    }
}

fn midi_hz(note: u8) -> f64 {
    440.0 * 2.0_f64.powf((f64::from(note) - 69.0) / 12.0)
}

fn normalize_stereo(pcm: &mut [f32], target_peak: f32) {
    let peak = pcm.iter().fold(0.0_f32, |acc, &v| acc.max(v.abs()));
    if peak > 1e-6 {
        let gain = target_peak / peak;
        for sample in pcm {
            *sample *= gain;
        }
    }
}

/// Multi-region, 2-velocity-layer physical-inspired grand piano (inharmonic stiff
/// strings + felt hammer transient + stereo sympathetic detune).
fn build_grand_piano() -> SampleBank {
    let regions: &[(u8, u8, u8)] = &[
        (0, 41, 36),
        (42, 53, 48),
        (54, 65, 60),
        (66, 77, 72),
        (78, 127, 84),
    ];
    let layers: &[(f32, f32, f64, usize)] = &[(0.0, 0.62, 0.52, 10), (0.62, 1.0, 1.0, 18)];
    let frames = 22_050; // 0.5 s attack + resonant sustain tail
    let mut zones = Vec::with_capacity(regions.len() * layers.len());
    for &(key_low, key_high, root) in regions {
        let f0 = midi_hz(root);
        let inharmonicity = 0.00018 * (f0 / 261.63).powf(0.65);
        for &(vel_low, vel_high, brightness, harmonics) in layers {
            let mut pcm = vec![0.0_f32; frames * 2];
            for i in 0..frames {
                let t = i as f64 / SAMPLE_RATE;
                let hammer = (-t * 260.0).exp() * (TAU * (f0 * 4.7) * t).sin() * 0.18 * brightness;
                let (mut l, mut r) = (hammer, hammer * 0.92);
                for h in 1..=harmonics {
                    let n = h as f64;
                    let freq = f0 * n * (1.0 + inharmonicity * n * n).sqrt();
                    if freq >= SAMPLE_RATE * 0.44 {
                        break;
                    }
                    let decay = (1.1 + 0.55 * n.powf(1.25)) * (f0 / 261.63).powf(0.3);
                    let amp = (brightness.powf(n * 0.14) / n.powf(1.25)) * (-t * decay).exp();
                    let detune = 1.0 + 0.00045 * (n - 1.0);
                    l += amp * (TAU * freq * t).sin();
                    r += amp * (TAU * freq * detune * t + 0.14 * n).sin();
                }
                let env = (1.0 - (-t * 600.0).exp()) * (-t * 0.85).exp();
                pcm[i * 2] = (l * env) as f32;
                pcm[i * 2 + 1] = (r * env) as f32;
            }
            normalize_stereo(&mut pcm, 0.82);
            let spec = SampleZoneSpec {
                key_low,
                key_high,
                velocity_low: vel_low,
                velocity_high: vel_high,
                root_key: root,
                sample_rate: SAMPLE_RATE,
                channels: 2,
                loop_range: None,
            };
            zones.push(SampleZone::new(spec, pcm).expect("valid piano zone"));
        }
    }
    SampleBank::new(zones).expect("valid piano bank")
}

/// Multi-region, 2-velocity-layer electric tine piano (warm fundamental body +
/// metallic bell overtone tine + soft-vs-barking velocity layer).
fn build_electric_piano() -> SampleBank {
    let regions: &[(u8, u8, u8)] = &[(0, 47, 40), (48, 59, 52), (60, 71, 64), (72, 127, 76)];
    let layers: &[(f32, f32, f64)] = &[(0.0, 0.65, 0.38), (0.65, 1.0, 1.0)];
    let frames = 22_050;
    let mut zones = Vec::with_capacity(regions.len() * layers.len());
    for &(key_low, key_high, root) in regions {
        let f0 = midi_hz(root);
        for &(vel_low, vel_high, bark) in layers {
            let mut pcm = vec![0.0_f32; frames * 2];
            for i in 0..frames {
                let t = i as f64 / SAMPLE_RATE;
                let body = (TAU * f0 * t).sin() * (-t * 1.15).exp()
                    + 0.34 * bark * (TAU * f0 * 2.0 * t).sin() * (-t * 2.4).exp()
                    + 0.16 * bark * (TAU * f0 * 3.0 * t).sin() * (-t * 4.2).exp();
                let tine = (0.28 * bark * (TAU * f0 * 6.27 * t).sin()
                    + 0.14 * bark * (TAU * f0 * 11.4 * t).sin())
                    * (-t * 18.0).exp();
                let env = 1.0 - (-t * 850.0).exp();
                let l = (body + tine) * env;
                let r = (body * 0.98 + tine * 1.04) * env;
                pcm[i * 2] = l as f32;
                pcm[i * 2 + 1] = r as f32;
            }
            normalize_stereo(&mut pcm, 0.84);
            let spec = SampleZoneSpec {
                key_low,
                key_high,
                velocity_low: vel_low,
                velocity_high: vel_high,
                root_key: root,
                sample_rate: SAMPLE_RATE,
                channels: 2,
                loop_range: None,
            };
            zones.push(SampleZone::new(spec, pcm).expect("valid ep zone"));
        }
    }
    SampleBank::new(zones).expect("valid ep bank")
}

/// Looped multi-region free-reed accordion (dual detuned musette reeds + nasal formant body).
fn build_accordion() -> SampleBank {
    let regions: &[(u8, u8, u8)] = &[(0, 53, 48), (54, 65, 60), (66, 77, 72), (78, 127, 84)];
    let mut zones = Vec::with_capacity(regions.len());
    for &(key_low, key_high, root) in regions {
        let f0 = midi_hz(root);
        let period = (SAMPLE_RATE / f0).round().max(16.0) as usize;
        let loop_cycles = (12_000 / period).max(12);
        let loop_len = period * loop_cycles;
        let pre = 512;
        let frames = pre + loop_len;
        let mut pcm = vec![0.0_f32; frames * 2];
        let exact_f0 = SAMPLE_RATE / period as f64;
        for i in 0..frames {
            let t = i as f64 / SAMPLE_RATE;
            let (mut l, mut r) = (0.0_f64, 0.0_f64);
            for h in 1..=14 {
                let n = h as f64;
                let freq = exact_f0 * n;
                if freq >= SAMPLE_RATE * 0.42 {
                    break;
                }
                let formant = 1.0 + 0.65 * (-((n - 4.5) / 1.8).powi(2)).exp();
                let parity = if h % 2 == 1 { 1.0 } else { 0.58 };
                let amp = (parity * formant) / n.powf(1.1);
                l += amp * (TAU * freq * t).sin();
                r += amp * (TAU * (freq + 0.85) * t + 0.25 * n).sin();
            }
            let attack = 1.0 - (-t * 140.0).exp();
            pcm[i * 2] = (l * attack) as f32;
            pcm[i * 2 + 1] = (r * attack) as f32;
        }
        normalize_stereo(&mut pcm, 0.8);
        let spec = SampleZoneSpec {
            key_low,
            key_high,
            velocity_low: 0.0,
            velocity_high: 1.0,
            root_key: root,
            sample_rate: SAMPLE_RATE,
            channels: 2,
            loop_range: Some(pre..frames),
        };
        zones.push(SampleZone::new(spec, pcm).expect("valid accordion zone"));
    }
    SampleBank::new(zones).expect("valid accordion bank")
}

/// Looped multi-region 9-drawbar tonewheel organ with subtle key-click attack.
fn build_tonewheel_organ() -> SampleBank {
    let drawbars: &[(f64, f64)] = &[
        (0.5, 0.55),
        (1.0, 1.0),
        (1.5, 0.52),
        (2.0, 0.72),
        (3.0, 0.35),
        (4.0, 0.45),
        (5.0, 0.18),
        (6.0, 0.22),
        (8.0, 0.30),
    ];
    let regions: &[(u8, u8, u8)] = &[(0, 53, 48), (54, 65, 60), (66, 127, 72)];
    let mut zones = Vec::with_capacity(regions.len());
    for &(key_low, key_high, root) in regions {
        let f0 = midi_hz(root);
        let period = (SAMPLE_RATE / (f0 * 0.5)).round().max(32.0) as usize;
        let loop_cycles = (8_000 / period).max(8);
        let loop_len = period * loop_cycles;
        let pre = 384;
        let frames = pre + loop_len;
        let mut pcm = vec![0.0_f32; frames * 2];
        let base = SAMPLE_RATE / period as f64;
        for i in 0..frames {
            let t = i as f64 / SAMPLE_RATE;
            let mut s = 0.0_f64;
            for &(mult, weight) in drawbars {
                let freq = base * (mult * 2.0);
                if freq < SAMPLE_RATE * 0.44 {
                    s += weight * (TAU * freq * t).sin();
                }
            }
            let click = (-t * 420.0).exp() * (TAU * 2400.0 * t).sin() * 0.15;
            let v = (s + click) as f32;
            pcm[i * 2] = v;
            pcm[i * 2 + 1] = v;
        }
        normalize_stereo(&mut pcm, 0.8);
        let spec = SampleZoneSpec {
            key_low,
            key_high,
            velocity_low: 0.0,
            velocity_high: 1.0,
            root_key: root,
            sample_rate: SAMPLE_RATE,
            channels: 2,
            loop_range: Some(pre..frames),
        };
        zones.push(SampleZone::new(spec, pcm).expect("valid organ zone"));
    }
    SampleBank::new(zones).expect("valid organ bank")
}

/// Looped multi-region stereo bowed string ensemble with wood body formants.
fn build_bowed_strings() -> SampleBank {
    let regions: &[(u8, u8, u8)] = &[(0, 47, 43), (48, 59, 55), (60, 71, 67), (72, 127, 79)];
    let mut zones = Vec::with_capacity(regions.len());
    for &(key_low, key_high, root) in regions {
        let f0 = midi_hz(root);
        let period = (SAMPLE_RATE / f0).round().max(16.0) as usize;
        let loop_cycles = (14_000 / period).max(16);
        let loop_len = period * loop_cycles;
        let pre = 1024;
        let frames = pre + loop_len;
        let mut pcm = vec![0.0_f32; frames * 2];
        let exact_f0 = SAMPLE_RATE / period as f64;
        for i in 0..frames {
            let t = i as f64 / SAMPLE_RATE;
            let (mut l, mut r) = (0.0_f64, 0.0_f64);
            for h in 1..=16 {
                let n = h as f64;
                let freq = exact_f0 * n;
                if freq >= SAMPLE_RATE * 0.42 {
                    break;
                }
                let wood = 1.0
                    + 0.5 * (-((n - 3.2) / 1.4).powi(2)).exp()
                    + 0.35 * (-((n - 8.5) / 2.0).powi(2)).exp();
                let amp = wood / n.powf(1.18);
                l += amp * (TAU * freq * t + 0.31 * n).sin();
                r += amp * (TAU * (freq * 1.0012) * t + 1.17 * n).sin();
            }
            let bow = 1.0 - (-t * 28.0).exp();
            pcm[i * 2] = (l * bow) as f32;
            pcm[i * 2 + 1] = (r * bow) as f32;
        }
        normalize_stereo(&mut pcm, 0.78);
        let spec = SampleZoneSpec {
            key_low,
            key_high,
            velocity_low: 0.0,
            velocity_high: 1.0,
            root_key: root,
            sample_rate: SAMPLE_RATE,
            channels: 2,
            loop_range: Some(pre..frames),
        };
        zones.push(SampleZone::new(spec, pcm).expect("valid strings zone"));
    }
    SampleBank::new(zones).expect("valid strings bank")
}
