// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::Arc;
use std::sync::atomic::AtomicU32;

use nih_plug::prelude::*;
#[cfg(feature = "editor")]
use plugkit::live::LiveEdits;

#[derive(Params)]
pub struct WaveParams {
    #[id = "frame-size"]
    pub frame_size: IntParam,
    #[id = "position"]
    pub position: FloatParam,
    #[id = "voices"]
    pub voices: IntParam,
    #[id = "detune"]
    pub detune: FloatParam,
    #[id = "spread"]
    pub spread: FloatParam,
    #[id = "phase"]
    pub phase: FloatParam,
    #[id = "sub"]
    pub sub: FloatParam,
    #[id = "noise"]
    pub noise: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "sustain"]
    pub sustain: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "level"]
    pub level: FloatParam,
    #[id = "filter-mode"]
    pub filter_mode: IntParam,
    #[id = "cutoff"]
    pub cutoff: FloatParam,
    #[id = "resonance"]
    pub resonance: FloatParam,
    #[id = "mod-mode"]
    pub mod_mode: IntParam,
    #[id = "mod-ratio"]
    pub mod_ratio: FloatParam,
    #[id = "mod-depth"]
    pub mod_depth: FloatParam,
    #[id = "warp-mode"]
    pub warp_mode: IntParam,
    #[id = "warp-amount"]
    pub warp_amount: FloatParam,
    /// Current host rate for the response display.
    pub rate: AtomicU32,
    #[persist = "wavetable"]
    pub table: crate::table::TableStore,
    /// Edits shared by this instance's editor and audio renderer.
    #[cfg(feature = "editor")]
    pub live: Arc<LiveEdits>,
}

impl Default for WaveParams {
    fn default() -> Self {
        let fraction = |name: &str, default: f32| {
            FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(Arc::new(|v| format!("{:.1}%", 100.0 * v)))
                .with_string_to_value(Arc::new(|s| {
                    s.trim().trim_end_matches('%').trim().parse::<f32>().ok().map(|v| v / 100.0)
                }))
        };
        let seconds = |name: &str, default: f32| {
            FloatParam::new(
                name,
                default,
                FloatRange::Skewed { min: 0.001, max: 5.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" s")
        };
        let choice = |name: &str, labels: &'static [&'static str]| {
            IntParam::new(name, 0, IntRange::Linear { min: 0, max: labels.len() as i32 - 1 })
                .with_value_to_string(Arc::new(move |v| labels[v.clamp(0, labels.len() as i32 - 1) as usize].into()))
                .with_string_to_value(Arc::new(move |s| {
                    labels.iter().position(|v| v.eq_ignore_ascii_case(s.trim())).map(|i| i as i32)
                }))
        };
        Self {
            frame_size: IntParam::new("Import frame size", 3, IntRange::Linear { min: 0, max: 4 })
                .non_automatable()
                .with_value_to_string(Arc::new(|v| (256u32 << v.clamp(0, 4)).to_string()))
                .with_string_to_value(Arc::new(|s| {
                    let n = s.trim().parse::<u32>().ok()?;
                    (256..=4096).contains(&n).then_some(())?;
                    n.is_power_of_two().then_some(n.trailing_zeros() as i32 - 8)
                })),
            position: fraction("Frame position", 0.0),
            voices: IntParam::new("Unison voices", 1, IntRange::Linear { min: 1, max: 4 }),
            detune: FloatParam::new("Unison detune", 12.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_unit(" ct"),
            spread: fraction("Stereo spread", 0.5),
            phase: fraction("Start phase", 0.0),
            sub: fraction("Sub level", 0.0),
            noise: fraction("Noise level", 0.0),
            attack: seconds("Attack", 0.008),
            decay: seconds("Decay", 0.18),
            sustain: fraction("Sustain", 0.75),
            release: seconds("Release", 0.22),
            level: fraction("Output level", 0.2),
            filter_mode: IntParam::new("Filter mode", 0, IntRange::Linear { min: 0, max: 4 })
                .with_value_to_string(Arc::new(|v| {
                    ["Bypass", "Low pass", "Band pass", "High pass", "Notch"][v.clamp(0, 4) as usize].into()
                }))
                .with_string_to_value(Arc::new(|s| {
                    ["Bypass", "Low pass", "Band pass", "High pass", "Notch"]
                        .iter()
                        .position(|v| v.eq_ignore_ascii_case(s.trim()))
                        .map(|i| i as i32)
                })),
            cutoff: FloatParam::new(
                "Filter cutoff",
                12000.0,
                FloatRange::Skewed { min: 20.0, max: 20000.0, factor: FloatRange::skew_factor(-2.5) },
            )
            .with_unit(" Hz"),
            resonance: FloatParam::new(
                "Filter resonance",
                0.707,
                FloatRange::Skewed { min: 0.5, max: 20.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" Q"),
            mod_mode: choice("Modulation mode", &["Off", "Frequency", "Phase", "Ring"]),
            mod_ratio: FloatParam::new(
                "Modulator ratio",
                1.0,
                FloatRange::Skewed { min: 0.125, max: 8.0, factor: FloatRange::skew_factor(-1.0) },
            )
            .with_unit(" x"),
            mod_depth: fraction("Modulation depth", 0.0),
            warp_mode: choice("Phase warp", &["Off", "Bend", "Asymmetric", "Fold"]),
            warp_amount: fraction("Warp amount", 0.0),
            rate: AtomicU32::new(48000.0f32.to_bits()),
            table: Default::default(),
            #[cfg(feature = "editor")]
            live: Arc::default(),
        }
    }
}

impl WaveParams {
    pub fn settings(&self) -> crate::synth::Settings {
        macro_rules! value {
            ($field:ident) => {{
                #[cfg(feature = "editor")]
                {
                    self.live.value(&self.$field)
                }
                #[cfg(not(feature = "editor"))]
                {
                    self.$field.value()
                }
            }};
        }
        crate::synth::Settings {
            position: value!(position),
            unison: value!(voices).clamp(1, 4) as usize,
            detune: value!(detune),
            spread: value!(spread),
            phase: value!(phase),
            sub: value!(sub),
            noise: value!(noise),
            attack: value!(attack),
            decay: value!(decay),
            sustain: value!(sustain),
            release: value!(release),
            level: value!(level),
            filter_mode: crate::filter::Mode::from_index(value!(filter_mode)),
            cutoff: value!(cutoff),
            resonance: value!(resonance),
            modulation: crate::modulation::Settings {
                mode: crate::modulation::Mode::from_index(value!(mod_mode)),
                ratio: value!(mod_ratio),
                depth: value!(mod_depth),
                warp: crate::modulation::Warp::from_index(value!(warp_mode)),
                amount: value!(warp_amount),
            },
        }
    }
}
