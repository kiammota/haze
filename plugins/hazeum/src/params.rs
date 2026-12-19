// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::Arc;
use std::sync::atomic::AtomicU32;

use nih_plug::prelude::*;
#[cfg(feature = "editor")]
use plugkit::live::LiveEdits;

fn choice(name: &str, labels: &'static [&'static str]) -> IntParam {
    IntParam::new(name, 0, IntRange::Linear { min: 0, max: labels.len() as i32 - 1 })
        .with_value_to_string(Arc::new(move |v| labels[v.clamp(0, labels.len() as i32 - 1) as usize].into()))
        .with_string_to_value(Arc::new(move |s| {
            labels.iter().position(|v| v.eq_ignore_ascii_case(s.trim())).map(|i| i as i32)
        }))
}

#[derive(Params)]
pub struct LfoParams {
    #[id = "wave"]
    pub wave: IntParam,
    #[id = "rate"]
    pub rate: FloatParam,
}

impl Default for LfoParams {
    fn default() -> Self {
        Self {
            wave: choice("Shape", &["Sine", "Triangle", "Ramp", "Square"]),
            rate: FloatParam::new(
                "Rate",
                1.0,
                FloatRange::Skewed { min: 0.02, max: 40.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" Hz"),
        }
    }
}

#[derive(Params)]
pub struct RouteParams {
    #[id = "source"]
    pub source: IntParam,
    #[id = "target"]
    pub target: IntParam,
    #[id = "amount"]
    pub amount: FloatParam,
}

impl Default for RouteParams {
    fn default() -> Self {
        Self {
            source: choice("Source", &["Off", "LFO 1", "LFO 2", "Velocity", "Key"]),
            target: choice("Destination", &["Off", "Frame", "Pitch", "Level", "Pan", "Cutoff", "FM depth", "Warp"]),
            amount: FloatParam::new("Amount", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(Arc::new(|v| format!("{:+.1}%", v * 100.0)))
                .with_string_to_value(Arc::new(|s| {
                    s.trim().trim_end_matches('%').trim().parse::<f32>().ok().map(|v| v / 100.0)
                })),
        }
    }
}

#[derive(Params)]
pub struct EffectParams {
    #[id = "chorus-mix"]
    pub chorus_mix: FloatParam,
    #[id = "chorus-rate"]
    pub chorus_rate: FloatParam,
    #[id = "chorus-depth"]
    pub chorus_depth: FloatParam,
    #[id = "delay-mix"]
    pub delay_mix: FloatParam,
    #[id = "delay-time"]
    pub delay_time: FloatParam,
    #[id = "delay-feedback"]
    pub delay_feedback: FloatParam,
    #[id = "delay-mode"]
    pub delay_mode: IntParam,
}

impl Default for EffectParams {
    fn default() -> Self {
        let fraction = |name: &str, value, max| {
            FloatParam::new(name, value, FloatRange::Linear { min: 0.0, max })
                .with_value_to_string(Arc::new(|v| format!("{:.1}%", v * 100.0)))
                .with_string_to_value(Arc::new(|s| {
                    s.trim().trim_end_matches('%').trim().parse::<f32>().ok().map(|v| v / 100.0)
                }))
        };
        Self {
            chorus_mix: fraction("Chorus mix", 0.0, 1.0),
            chorus_rate: FloatParam::new(
                "Chorus rate",
                0.8,
                FloatRange::Skewed { min: 0.1, max: 5.0, factor: FloatRange::skew_factor(-1.0) },
            )
            .with_unit(" Hz"),
            chorus_depth: fraction("Chorus depth", 0.5, 1.0),
            delay_mix: fraction("Delay mix", 0.0, 1.0),
            delay_time: FloatParam::new(
                "Delay time",
                0.25,
                FloatRange::Skewed { min: 0.01, max: 1.5, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" s"),
            delay_feedback: fraction("Delay feedback", 0.35, 0.9),
            delay_mode: choice("Delay routing", &["Stereo", "Ping-pong"]),
        }
    }
}

#[derive(Params)]
pub struct WaveParams {
    #[id = "oversampling"]
    pub oversampling: IntParam,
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
    #[id = "voice-mode"]
    pub voice_mode: IntParam,
    #[id = "glide"]
    pub glide: FloatParam,
    #[nested(id_prefix = "fx", group = "Effects")]
    pub effects: EffectParams,
    #[nested(id_prefix = "lfo1", group = "LFO 1")]
    pub lfo1: LfoParams,
    #[nested(id_prefix = "lfo2", group = "LFO 2")]
    pub lfo2: LfoParams,
    #[nested(id_prefix = "route1", group = "Route 1")]
    pub route1: RouteParams,
    #[nested(id_prefix = "route2", group = "Route 2")]
    pub route2: RouteParams,
    #[nested(id_prefix = "route3", group = "Route 3")]
    pub route3: RouteParams,
    #[nested(id_prefix = "route4", group = "Route 4")]
    pub route4: RouteParams,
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
        Self {
            oversampling: IntParam::new("Oversampling", 0, IntRange::Linear { min: 0, max: 2 })
                .with_value_to_string(Arc::new(|v| ["1x", "2x", "4x"][v.clamp(0, 2) as usize].into()))
                .with_string_to_value(Arc::new(|s| match s.trim().trim_end_matches(['x', 'X']) {
                    "1" => Some(0),
                    "2" => Some(1),
                    "4" => Some(2),
                    _ => None,
                })),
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
            voice_mode: choice("Voice mode", &["Poly", "Mono", "Legato"]),
            glide: FloatParam::new(
                "Portamento",
                0.0,
                FloatRange::Skewed { min: 0.0, max: 2.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" s"),
            effects: Default::default(),
            lfo1: Default::default(),
            lfo2: Default::default(),
            route1: Default::default(),
            route2: Default::default(),
            route3: Default::default(),
            route4: Default::default(),
            rate: AtomicU32::new(48000.0f32.to_bits()),
            table: Default::default(),
            #[cfg(feature = "editor")]
            live: Arc::default(),
        }
    }
}

impl WaveParams {
    pub fn effects(&self) -> crate::effects::Settings {
        macro_rules! value {
            ($field:ident) => {{
                #[cfg(feature = "editor")]
                {
                    self.live.value(&self.effects.$field)
                }
                #[cfg(not(feature = "editor"))]
                {
                    self.effects.$field.value()
                }
            }};
        }
        crate::effects::Settings {
            chorus_mix: value!(chorus_mix),
            chorus_rate: value!(chorus_rate),
            chorus_depth: value!(chorus_depth),
            delay_mix: value!(delay_mix),
            delay_time: value!(delay_time),
            delay_feedback: value!(delay_feedback),
            ping_pong: value!(delay_mode) != 0,
        }
    }

    pub fn oversampling(&self) -> crate::oversample::Factor {
        #[cfg(feature = "editor")]
        let value = self.live.value(&self.oversampling) as i32;
        #[cfg(not(feature = "editor"))]
        let value = self.oversampling.value();
        crate::oversample::Factor::from_index(value)
    }

    pub fn settings(&self) -> crate::synth::Settings {
        macro_rules! value {
            ($($field:ident).+) => {{
                #[cfg(feature = "editor")]
                {
                    self.live.value(&self.$($field).+)
                }
                #[cfg(not(feature = "editor"))]
                {
                    self.$($field).+.value()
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
            matrix: crate::matrix::Settings {
                lfos: [
                    crate::matrix::Lfo {
                        wave: crate::matrix::Wave::from_index(value!(lfo1.wave)),
                        rate: value!(lfo1.rate),
                    },
                    crate::matrix::Lfo {
                        wave: crate::matrix::Wave::from_index(value!(lfo2.wave)),
                        rate: value!(lfo2.rate),
                    },
                ],
                routes: [
                    crate::matrix::Route {
                        source: crate::matrix::Source::from_index(value!(route1.source)),
                        target: crate::matrix::Target::from_index(value!(route1.target)),
                        amount: value!(route1.amount),
                    },
                    crate::matrix::Route {
                        source: crate::matrix::Source::from_index(value!(route2.source)),
                        target: crate::matrix::Target::from_index(value!(route2.target)),
                        amount: value!(route2.amount),
                    },
                    crate::matrix::Route {
                        source: crate::matrix::Source::from_index(value!(route3.source)),
                        target: crate::matrix::Target::from_index(value!(route3.target)),
                        amount: value!(route3.amount),
                    },
                    crate::matrix::Route {
                        source: crate::matrix::Source::from_index(value!(route4.source)),
                        target: crate::matrix::Target::from_index(value!(route4.target)),
                        amount: value!(route4.amount),
                    },
                ],
            },
            voice_mode: crate::synth::VoiceMode::from_index(value!(voice_mode)),
            glide: value!(glide),
        }
    }
}
