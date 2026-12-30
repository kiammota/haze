// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::{Arc, Mutex};
use std::sync::atomic::AtomicU32;

use nih_plug::prelude::*;
#[cfg(feature = "editor")]
use plugkit::live::LiveEdits;

/// Container ID, preset ID, display name, parameter baseline, table hash and curve hash.
/// This metadata is persisted with the sound and is never accessed by the audio callback.
pub type StoredPresetIdentity = (String, String, String, Vec<(String, f32)>, u64, u64);

fn choice(name: &str, labels: &'static [&'static str]) -> IntParam {
    IntParam::new(
        name,
        0,
        IntRange::Linear {
            min: 0,
            max: labels.len() as i32 - 1,
        },
    )
    .with_value_to_string(Arc::new(move |v| {
        labels[v.clamp(0, labels.len() as i32 - 1) as usize].into()
    }))
    .with_string_to_value(Arc::new(move |s| {
        labels
            .iter()
            .position(|v| v.eq_ignore_ascii_case(s.trim()))
            .map(|i| i as i32)
    }))
}

fn choice_default(name: &str, labels: &'static [&'static str], default: i32) -> IntParam {
    IntParam::new(
        name,
        default,
        IntRange::Linear {
            min: 0,
            max: labels.len() as i32 - 1,
        },
    )
    .with_value_to_string(Arc::new(move |v| {
        labels[v.clamp(0, labels.len() as i32 - 1) as usize].into()
    }))
    .with_string_to_value(Arc::new(move |s| {
        labels
            .iter()
            .position(|v| v.eq_ignore_ascii_case(s.trim()))
            .map(|i| i as i32)
    }))
}

fn legacy_choice(name: &str, labels: &'static [&'static str]) -> IntParam {
    IntParam::new(
        name,
        0,
        IntRange::Linear {
            min: 0,
            max: labels.len() as i32,
        },
    )
    .with_value_to_string(Arc::new(move |v| {
        if v <= 0 {
            "Legacy".into()
        } else {
            labels[(v as usize - 1).min(labels.len() - 1)].into()
        }
    }))
    .with_string_to_value(Arc::new(move |s| {
        if s.trim().eq_ignore_ascii_case("Legacy") {
            Some(0)
        } else {
            labels
                .iter()
                .position(|v| v.eq_ignore_ascii_case(s.trim()))
                .map(|i| i as i32 + 1)
        }
    }))
}

fn fraction(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_value_to_string(Arc::new(|v| format!("{:.1}%", v * 100.0)))
        .with_string_to_value(Arc::new(|s| {
            s.trim()
                .trim_end_matches('%')
                .trim()
                .parse::<f32>()
                .ok()
                .map(|v| v / 100.0)
        }))
}

fn bipolar(name: &str, default: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Linear {
            min: -1.0,
            max: 1.0,
        },
    )
    .with_value_to_string(Arc::new(|v| format!("{:+.1}%", v * 100.0)))
    .with_string_to_value(Arc::new(|s| {
        s.trim()
            .trim_end_matches('%')
            .trim()
            .parse::<f32>()
            .ok()
            .map(|v| v / 100.0)
    }))
}

fn linear(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
}

fn seconds(name: &str, default: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min: 0.001,
            max: 5.0,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_unit(" s")
}

/// Stable indices shared by the host parameters, editor and modulation renderer.
pub const SOURCE_V2: &[&str] = &[
    "Off",
    "LFO 1",
    "LFO 2",
    "Velocity",
    "Key",
    "LFO 3",
    "LFO 4",
    "Envelope 1",
    "Envelope 2",
    "Envelope 3",
    "Wheel",
    "Macro 1",
    "Macro 2",
    "Macro 3",
    "Macro 4",
    "Aftertouch",
    "Random",
];
pub const TARGET_V2: &[&str] = &[
    "Off",
    "Frame",
    "Pitch",
    "Level",
    "Pan",
    "Cutoff",
    "Modulation depth",
    "Warp",
    "Osc A pitch",
    "Osc A fine",
    "Osc A gain",
    "Osc A pan",
    "Osc A detune",
    "Osc A spread",
    "Osc A blend",
    "Osc B frame",
    "Osc B pitch",
    "Osc B fine",
    "Osc B gain",
    "Osc B pan",
    "Osc B detune",
    "Osc B spread",
    "Osc B blend",
    "Osc C frame",
    "Osc C pitch",
    "Osc C fine",
    "Osc C gain",
    "Osc C pan",
    "Osc C detune",
    "Osc C spread",
    "Osc C blend",
    "Modulator ratio",
    "Warp 2",
    "Filter 1 resonance",
    "Filter 2 cutoff",
    "Filter 2 resonance",
    "Sub level",
    "Sub pan",
    "Noise level",
    "Noise pan",
];
pub const DIVISIONS: &[&str] = &[
    "Whole",
    "Half",
    "Quarter",
    "Eighth",
    "1/16",
    "1/32",
    "1/64",
    "Half triplet",
    "Quarter triplet",
    "Eighth triplet",
    "1/16 triplet",
    "Half dotted",
    "Quarter dotted",
    "Eighth dotted",
    "1/16 dotted",
];
pub const RETRIGGERS: &[&str] = &["Note", "Free"];
pub const POLARITIES: &[&str] = &["Native", "Bipolar", "Unipolar"];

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
                FloatRange::Skewed {
                    min: 0.02,
                    max: 40.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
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
            target: choice(
                "Destination",
                &[
                    "Off", "Frame", "Pitch", "Level", "Pan", "Cutoff", "FM depth", "Warp",
                ],
            ),
            amount: FloatParam::new(
                "Amount",
                0.0,
                FloatRange::Linear {
                    min: -1.0,
                    max: 1.0,
                },
            )
            .with_value_to_string(Arc::new(|v| format!("{:+.1}%", v * 100.0)))
            .with_string_to_value(Arc::new(|s| {
                s.trim()
                    .trim_end_matches('%')
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .map(|v| v / 100.0)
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
                    s.trim()
                        .trim_end_matches('%')
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .map(|v| v / 100.0)
                }))
        };
        Self {
            chorus_mix: fraction("Chorus mix", 0.0, 1.0),
            chorus_rate: FloatParam::new(
                "Chorus rate",
                0.8,
                FloatRange::Skewed {
                    min: 0.1,
                    max: 5.0,
                    factor: FloatRange::skew_factor(-1.0),
                },
            )
            .with_unit(" Hz"),
            chorus_depth: fraction("Chorus depth", 0.5, 1.0),
            delay_mix: fraction("Delay mix", 0.0, 1.0),
            delay_time: FloatParam::new(
                "Delay time",
                0.25,
                FloatRange::Skewed {
                    min: 0.01,
                    max: 1.5,
                    factor: FloatRange::skew_factor(-2.0),
                },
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
    /// Transient editor audition state, never persisted or automated.
    #[cfg(feature = "editor")]
    pub preview: Arc<crate::preview::PreviewKey>,
    /// Live MIDI / Piano Roll active note bitmask for keyboard visual sync.
    #[cfg(feature = "editor")]
    pub active_notes: Arc<crate::preview::ActiveNotes>,
    // Keep new parameters after every legacy parameter. Hosts may persist parameters by index,
    // so adding this nested module anywhere earlier would redirect existing automation.
    #[nested(id_prefix = "ob", group = "Oscillator B")]
    pub osc_b: OscillatorBParams,
    #[nested(id_prefix = "oa", group = "Oscillator A")]
    pub osc_a: OscillatorAParams,
    #[nested(id_prefix = "ob", group = "Oscillator B options")]
    pub osc_b_options: OscillatorOptions,
    #[nested(id_prefix = "oc", group = "Oscillator C")]
    pub osc_c: OscillatorBParams,
    #[nested(id_prefix = "oc", group = "Oscillator C options")]
    pub osc_c_options: OscillatorOptions,
    #[id = "warp2-mode"]
    pub warp2_mode: IntParam,
    #[id = "warp2-amount"]
    pub warp2_amount: FloatParam,
    #[nested(id_prefix = "sub", group = "Sub oscillator")]
    pub sub_options: SubParams,
    #[id = "noise_pan"]
    pub noise_pan: FloatParam,
    #[nested(id_prefix = "f2", group = "Filter 2")]
    pub filter2: FilterParams,
    #[nested(id_prefix = "routing", group = "Routing")]
    pub routing: RoutingParams,
    #[nested(id_prefix = "lfo1", group = "LFO 1 options")]
    pub lfo1_options: LfoOptions,
    #[nested(id_prefix = "lfo2", group = "LFO 2 options")]
    pub lfo2_options: LfoOptions,
    #[nested(id_prefix = "lfo3", group = "LFO 3")]
    pub lfo3: ExtendedLfoParams,
    #[nested(id_prefix = "lfo4", group = "LFO 4")]
    pub lfo4: ExtendedLfoParams,
    #[nested(id_prefix = "env1", group = "Envelope 1 curves")]
    pub env1: EnvelopeCurves,
    #[nested(id_prefix = "env2", group = "Envelope 2")]
    pub env2: EnvelopeParams,
    #[nested(id_prefix = "env3", group = "Envelope 3")]
    pub env3: EnvelopeParams,
    #[id = "macro1"]
    pub macro1: FloatParam,
    #[id = "macro2"]
    pub macro2: FloatParam,
    #[id = "macro3"]
    pub macro3: FloatParam,
    #[id = "macro4"]
    pub macro4: FloatParam,
    #[nested(id_prefix = "route1", group = "Route 1 options")]
    pub route1_options: RouteOptions,
    #[nested(id_prefix = "route2", group = "Route 2 options")]
    pub route2_options: RouteOptions,
    #[nested(id_prefix = "route3", group = "Route 3 options")]
    pub route3_options: RouteOptions,
    #[nested(id_prefix = "route4", group = "Route 4 options")]
    pub route4_options: RouteOptions,
    #[nested(id_prefix = "route5", group = "Route 5")]
    pub route5: ExtendedRouteParams,
    #[nested(id_prefix = "route6", group = "Route 6")]
    pub route6: ExtendedRouteParams,
    #[nested(id_prefix = "route7", group = "Route 7")]
    pub route7: ExtendedRouteParams,
    #[nested(id_prefix = "route8", group = "Route 8")]
    pub route8: ExtendedRouteParams,
    #[nested(id_prefix = "route9", group = "Route 9")]
    pub route9: ExtendedRouteParams,
    #[nested(id_prefix = "route10", group = "Route 10")]
    pub route10: ExtendedRouteParams,
    #[nested(id_prefix = "route11", group = "Route 11")]
    pub route11: ExtendedRouteParams,
    #[nested(id_prefix = "route12", group = "Route 12")]
    pub route12: ExtendedRouteParams,
    #[nested(id_prefix = "route13", group = "Route 13")]
    pub route13: ExtendedRouteParams,
    #[nested(id_prefix = "route14", group = "Route 14")]
    pub route14: ExtendedRouteParams,
    #[nested(id_prefix = "route15", group = "Route 15")]
    pub route15: ExtendedRouteParams,
    #[nested(id_prefix = "route16", group = "Route 16")]
    pub route16: ExtendedRouteParams,
    #[nested(id_prefix = "fx", group = "Effects options")]
    pub effects_extra: EffectExtras,
    #[persist = "wavetable-bank"]
    pub extra_tables: crate::table::ExtraTables,
    #[persist = "lfo-shapes"]
    pub shapes: crate::shapes::ShapeStore,
    #[persist = "preset-identity"]
    pub preset_identity: Mutex<Option<StoredPresetIdentity>>,
    // Appended after legacy parameters so existing automation indices remain stable.
    #[nested(id_prefix = "seq", group = "Sequencer")]
    pub sequence: crate::sequencer::SequenceParams,
    #[nested(id_prefix = "srca", group = "Oscillator A source")]
    pub source_a: crate::sources::SourceParams,
    #[nested(id_prefix = "srcb", group = "Oscillator B source")]
    pub source_b: crate::sources::SourceParams,
    #[nested(id_prefix = "srcc", group = "Oscillator C source")]
    pub source_c: crate::sources::SourceParams,
    #[persist = "sample-banks"]
    pub sources: crate::sources::SourceStore,
    #[nested(id_prefix = "fx", group = "Effects extended")]
    pub effects_extended: ExtendedEffectParams,
}

#[derive(Params)]
pub struct OscillatorAParams {
    #[id = "on"]
    pub enabled: BoolParam,
    #[id = "oct"]
    pub octave: IntParam,
    #[id = "semi"]
    pub semitone: IntParam,
    #[id = "fine"]
    pub fine: FloatParam,
    #[id = "lvl"]
    pub level: FloatParam,
    #[id = "pan"]
    pub pan: FloatParam,
    #[id = "table"]
    pub table: IntParam,
    #[id = "rand"]
    pub random_phase: FloatParam,
    #[id = "blend"]
    pub blend: FloatParam,
}

impl Default for OscillatorAParams {
    fn default() -> Self {
        Self {
            enabled: BoolParam::new("Oscillator A enabled", true),
            octave: IntParam::new("Octave", 0, IntRange::Linear { min: -4, max: 4 }),
            semitone: IntParam::new("Semitone", 0, IntRange::Linear { min: -12, max: 12 }),
            fine: linear("Fine tune", 0.0, -100.0, 100.0).with_unit(" ct"),
            level: fraction("Oscillator gain", 1.0),
            pan: bipolar("Pan", 0.0),
            table: choice("Wavetable", &["Legacy", "Table 1", "Table 2", "Table 3"]),
            random_phase: fraction("Random phase", 0.0),
            blend: fraction("Unison blend", 1.0),
        }
    }
}

#[derive(Params)]
pub struct OscillatorOptions {
    #[id = "table"]
    pub table: IntParam,
    #[id = "follow"]
    pub follow: BoolParam,
    #[id = "pos"]
    pub position: FloatParam,
    #[id = "rand"]
    pub random_phase: FloatParam,
    #[id = "blend"]
    pub blend: FloatParam,
    #[id = "follow-table"]
    pub follow_table: BoolParam,
}

impl Default for OscillatorOptions {
    fn default() -> Self {
        Self {
            table: choice("Wavetable", &["Legacy", "Table 1", "Table 2", "Table 3"]),
            follow: BoolParam::new("Follow oscillator A position", true),
            position: fraction("Frame position", 0.0),
            random_phase: fraction("Random phase", 0.0),
            blend: fraction("Unison blend", 1.0),
            follow_table: BoolParam::new("Follow oscillator A wavetable", true),
        }
    }
}

#[derive(Params)]
pub struct SubParams {
    #[id = "shape"]
    pub shape: IntParam,
    #[id = "oct"]
    pub octave: IntParam,
    #[id = "ph"]
    pub phase: FloatParam,
    #[id = "pan"]
    pub pan: FloatParam,
}

impl Default for SubParams {
    fn default() -> Self {
        Self {
            shape: choice("Sub shape", &["Sine", "Triangle", "Saw", "Square"]),
            octave: IntParam::new("Sub octave", -1, IntRange::Linear { min: -3, max: -1 }),
            phase: fraction("Sub phase", 0.0),
            pan: bipolar("Sub pan", 0.0),
        }
    }
}

#[derive(Params)]
pub struct FilterParams {
    #[id = "mode"]
    pub mode: IntParam,
    #[id = "cutoff"]
    pub cutoff: FloatParam,
    #[id = "resonance"]
    pub resonance: FloatParam,
}

impl Default for FilterParams {
    fn default() -> Self {
        Self {
            mode: choice("Filter mode", crate::filter::MODE_NAMES),
            cutoff: FloatParam::new(
                "Filter cutoff",
                12000.0,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 20000.0,
                    factor: FloatRange::skew_factor(-2.5),
                },
            )
            .with_unit(" Hz"),
            resonance: FloatParam::new(
                "Filter resonance",
                0.707,
                FloatRange::Skewed {
                    min: 0.5,
                    max: 20.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_unit(" Q"),
        }
    }
}

#[derive(Params)]
pub struct RoutingParams {
    #[id = "mode"]
    pub mode: IntParam,
    #[id = "oa"]
    pub osc_a: IntParam,
    #[id = "ob"]
    pub osc_b: IntParam,
    #[id = "oc"]
    pub osc_c: IntParam,
    #[id = "sub"]
    pub sub: IntParam,
    #[id = "noise"]
    pub noise: IntParam,
}

impl Default for RoutingParams {
    fn default() -> Self {
        let source = || {
            choice(
                "Source routing",
                &["Filter 1", "Filter 2", "Direct", "Both"],
            )
        };
        Self {
            mode: choice("Filter topology", &["Serial", "Parallel"]),
            osc_a: source(),
            osc_b: source(),
            osc_c: source(),
            sub: source(),
            noise: source(),
        }
    }
}

#[derive(Params)]
pub struct OscillatorBParams {
    #[id = "on"]
    pub enabled: BoolParam,
    #[id = "oct"]
    pub octave: IntParam,
    #[id = "semi"]
    pub semitone: IntParam,
    #[id = "fine"]
    pub fine: FloatParam,
    #[id = "ph"]
    pub phase: FloatParam,
    #[id = "lvl"]
    pub level: FloatParam,
    #[id = "pan"]
    pub pan: FloatParam,
    #[id = "uni"]
    pub unison: IntParam,
    #[id = "det"]
    pub detune: FloatParam,
    #[id = "spr"]
    pub spread: FloatParam,
}

impl Default for OscillatorBParams {
    fn default() -> Self {
        let fraction = |name: &str, default: f32| {
            FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(Arc::new(|v| format!("{:.1}%", v * 100.0)))
                .with_string_to_value(Arc::new(|s| {
                    s.trim()
                        .trim_end_matches('%')
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .map(|v| v / 100.0)
                }))
        };

        Self {
            enabled: BoolParam::new("Oscillator B enabled", false),
            octave: IntParam::new("Octave", 0, IntRange::Linear { min: -4, max: 4 }),
            semitone: IntParam::new("Semitone", 0, IntRange::Linear { min: -12, max: 12 }),
            fine: FloatParam::new(
                "Fine tune",
                0.0,
                FloatRange::Linear {
                    min: -100.0,
                    max: 100.0,
                },
            )
            .with_unit(" ct"),
            phase: fraction("Start phase", 0.0),
            level: fraction("Level", 0.2),
            pan: FloatParam::new(
                "Pan",
                0.0,
                FloatRange::Linear {
                    min: -1.0,
                    max: 1.0,
                },
            )
            .with_value_to_string(Arc::new(|v| format!("{:+.0}%", v * 100.0)))
            .with_string_to_value(Arc::new(|s| {
                s.trim()
                    .trim_end_matches('%')
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .map(|v| v / 100.0)
            })),
            unison: IntParam::new(
                "Unison voices",
                1,
                IntRange::Linear {
                    min: 1,
                    max: crate::synth::MAX_UNISON as i32,
                },
            ),
            detune: FloatParam::new(
                "Unison detune",
                12.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: 100.0,
                },
            )
            .with_unit(" ct"),
            spread: fraction("Stereo spread", 0.5),
        }
    }
}

#[derive(Params)]
pub struct LfoOptions {
    #[id = "depth"]
    pub depth: FloatParam,
    #[id = "sync"]
    pub sync: BoolParam,
    #[id = "division"]
    pub division: IntParam,
    #[id = "retrigger"]
    pub retrigger: IntParam,
    #[id = "custom"]
    pub custom: BoolParam,
}

impl Default for LfoOptions {
    fn default() -> Self {
        Self {
            depth: fraction("LFO depth", 1.0),
            sync: BoolParam::new("Tempo sync", false),
            division: choice_default("Beat division", DIVISIONS, 2),
            retrigger: choice("Retrigger", RETRIGGERS),
            custom: BoolParam::new("Custom shape", false),
        }
    }
}

#[derive(Params)]
pub struct ExtendedLfoParams {
    #[id = "wave"]
    pub wave: IntParam,
    #[id = "rate"]
    pub rate: FloatParam,
    #[id = "depth"]
    pub depth: FloatParam,
    #[id = "sync"]
    pub sync: BoolParam,
    #[id = "division"]
    pub division: IntParam,
    #[id = "retrigger"]
    pub retrigger: IntParam,
    #[id = "custom"]
    pub custom: BoolParam,
}

impl Default for ExtendedLfoParams {
    fn default() -> Self {
        let lfo = LfoParams::default();
        let options = LfoOptions::default();
        Self {
            wave: lfo.wave,
            rate: lfo.rate,
            depth: options.depth,
            sync: options.sync,
            division: options.division,
            retrigger: options.retrigger,
            custom: options.custom,
        }
    }
}

#[derive(Params)]
pub struct EnvelopeCurves {
    #[id = "attack-curve"]
    pub attack_curve: FloatParam,
    #[id = "decay-curve"]
    pub decay_curve: FloatParam,
    #[id = "release-curve"]
    pub release_curve: FloatParam,
}

impl Default for EnvelopeCurves {
    fn default() -> Self {
        Self {
            attack_curve: linear("Attack curve", 0.0, -1.0, 1.0),
            decay_curve: linear("Decay curve", 0.0, -1.0, 1.0),
            release_curve: linear("Release curve", 0.0, -1.0, 1.0),
        }
    }
}

#[derive(Params)]
pub struct EnvelopeParams {
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "sustain"]
    pub sustain: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "attack-curve"]
    pub attack_curve: FloatParam,
    #[id = "decay-curve"]
    pub decay_curve: FloatParam,
    #[id = "release-curve"]
    pub release_curve: FloatParam,
}

impl Default for EnvelopeParams {
    fn default() -> Self {
        let curves = EnvelopeCurves::default();
        Self {
            attack: seconds("Attack", 0.008),
            decay: seconds("Decay", 0.18),
            sustain: fraction("Sustain", 0.75),
            release: seconds("Release", 0.22),
            attack_curve: curves.attack_curve,
            decay_curve: curves.decay_curve,
            release_curve: curves.release_curve,
        }
    }
}

#[derive(Params)]
pub struct RouteOptions {
    #[id = "source-v2"]
    pub source_v2: IntParam,
    #[id = "target-v2"]
    pub target_v2: IntParam,
    #[id = "polarity"]
    pub polarity: IntParam,
}

impl Default for RouteOptions {
    fn default() -> Self {
        Self {
            source_v2: legacy_choice("Source", SOURCE_V2),
            target_v2: legacy_choice("Destination", TARGET_V2),
            polarity: choice("Polarity", POLARITIES),
        }
    }
}

#[derive(Params)]
pub struct ExtendedRouteParams {
    #[id = "source"]
    pub source: IntParam,
    #[id = "target"]
    pub target: IntParam,
    #[id = "amount"]
    pub amount: FloatParam,
    #[id = "polarity"]
    pub polarity: IntParam,
}

impl Default for ExtendedRouteParams {
    fn default() -> Self {
        Self {
            source: choice("Source", SOURCE_V2),
            target: choice("Destination", TARGET_V2),
            amount: bipolar("Amount", 0.0),
            polarity: choice("Polarity", POLARITIES),
        }
    }
}

#[derive(Params)]
pub struct EffectExtras {
    #[id = "order"]
    pub order: IntParam,
    #[id = "distortion-mix"]
    pub distortion_mix: FloatParam,
    #[id = "distortion-drive"]
    pub distortion_drive: FloatParam,
    #[id = "phaser-mix"]
    pub phaser_mix: FloatParam,
    #[id = "phaser-rate"]
    pub phaser_rate: FloatParam,
    #[id = "phaser-depth"]
    pub phaser_depth: FloatParam,
    #[id = "phaser-feedback"]
    pub phaser_feedback: FloatParam,
    #[id = "reverb-mix"]
    pub reverb_mix: FloatParam,
    #[id = "reverb-size"]
    pub reverb_size: FloatParam,
    #[id = "reverb-damping"]
    pub reverb_damping: FloatParam,
    #[id = "eq-mix"]
    pub eq_mix: FloatParam,
    #[id = "eq-low"]
    pub eq_low: FloatParam,
    #[id = "eq-mid"]
    pub eq_mid: FloatParam,
    #[id = "eq-high"]
    pub eq_high: FloatParam,
    #[id = "compressor-mix"]
    pub compressor_mix: FloatParam,
    #[id = "compressor-threshold"]
    pub compressor_threshold: FloatParam,
    #[id = "compressor-ratio"]
    pub compressor_ratio: FloatParam,
    #[id = "compressor-attack"]
    pub compressor_attack: FloatParam,
    #[id = "compressor-release"]
    pub compressor_release: FloatParam,
}

impl Default for EffectExtras {
    fn default() -> Self {
        Self {
            order: IntParam::new("Effect order", 0, IntRange::Linear { min: 0, max: 5039 }),
            distortion_mix: fraction("Distortion mix", 0.0),
            distortion_drive: linear("Distortion drive", 4.0, 1.0, 32.0),
            phaser_mix: fraction("Phaser mix", 0.0),
            phaser_rate: linear("Phaser rate", 0.7, 0.05, 5.0).with_unit(" Hz"),
            phaser_depth: fraction("Phaser depth", 0.6),
            phaser_feedback: linear("Phaser feedback", 0.3, -0.85, 0.85),
            reverb_mix: fraction("Reverb mix", 0.0),
            reverb_size: linear("Reverb size", 0.65, 0.1, 0.95),
            reverb_damping: linear("Reverb damping", 0.4, 0.0, 0.95),
            eq_mix: fraction("EQ mix", 0.0),
            eq_low: linear("EQ low", 0.0, -12.0, 12.0).with_unit(" dB"),
            eq_mid: linear("EQ mid", 0.0, -12.0, 12.0).with_unit(" dB"),
            eq_high: linear("EQ high", 0.0, -12.0, 12.0).with_unit(" dB"),
            compressor_mix: fraction("Compressor mix", 0.0),
            compressor_threshold: linear("Compressor threshold", -18.0, -36.0, 0.0)
                .with_unit(" dB"),
            compressor_ratio: linear("Compressor ratio", 4.0, 1.0, 20.0),
            compressor_attack: linear("Compressor attack", 0.01, 0.001, 0.1).with_unit(" s"),
            compressor_release: linear("Compressor release", 0.15, 0.02, 1.0).with_unit(" s"),
        }
    }
}

#[derive(Params)]
pub struct ExtendedEffectParams {
    #[id = "ext-order"]
    pub ext_order: IntParam,
    #[id = "ext-route"]
    pub ext_route: IntParam,
    #[id = "flanger-mix"]
    pub flanger_mix: FloatParam,
    #[id = "flanger-rate"]
    pub flanger_rate: FloatParam,
    #[id = "flanger-depth"]
    pub flanger_depth: FloatParam,
    #[id = "flanger-feedback"]
    pub flanger_feedback: FloatParam,
    #[id = "crusher-mix"]
    pub crusher_mix: FloatParam,
    #[id = "crusher-bits"]
    pub crusher_bits: FloatParam,
    #[id = "crusher-downsample"]
    pub crusher_downsample: FloatParam,
    #[id = "crusher-drive"]
    pub crusher_drive: FloatParam,
    #[id = "stereo-mix"]
    pub stereo_mix: FloatParam,
    #[id = "stereo-width"]
    pub stereo_width: FloatParam,
    #[id = "stereo-haas"]
    pub stereo_haas: FloatParam,
    #[id = "stereo-mono-bass"]
    pub stereo_mono_bass: FloatParam,
    #[id = "mbcomp-mix"]
    pub mbcomp_mix: FloatParam,
    #[id = "mbcomp-amount"]
    pub mbcomp_amount: FloatParam,
    #[id = "mbcomp-low"]
    pub mbcomp_low: FloatParam,
    #[id = "mbcomp-mid"]
    pub mbcomp_mid: FloatParam,
    #[id = "mbcomp-high"]
    pub mbcomp_high: FloatParam,
    #[id = "filter-mix"]
    pub fx_filter_mix: FloatParam,
    #[id = "filter-mode"]
    pub fx_filter_mode: IntParam,
    #[id = "filter-cutoff"]
    pub fx_filter_cutoff: FloatParam,
    #[id = "filter-resonance"]
    pub fx_filter_resonance: FloatParam,
    #[id = "filter-drive"]
    pub fx_filter_drive: FloatParam,
}

impl Default for ExtendedEffectParams {
    fn default() -> Self {
        Self {
            ext_order: IntParam::new(
                "Extended effect order",
                0,
                IntRange::Linear { min: 0, max: 119 },
            ),
            ext_route: choice("Extended effect routing", &["Post", "Pre"]),
            flanger_mix: fraction("Flanger mix", 0.0),
            flanger_rate: linear("Flanger rate", 0.35, 0.05, 8.0).with_unit(" Hz"),
            flanger_depth: fraction("Flanger depth", 0.6),
            flanger_feedback: linear("Flanger feedback", 0.45, -0.85, 0.85),
            crusher_mix: fraction("Bitcrusher mix", 0.0),
            crusher_bits: linear("Bitcrusher bits", 8.0, 2.0, 16.0).with_unit(" bit"),
            crusher_downsample: linear("Bitcrusher downsample", 2.0, 1.0, 32.0).with_unit(" x"),
            crusher_drive: linear("Bitcrusher drive", 1.5, 1.0, 12.0),
            stereo_mix: fraction("Stereo enhancer mix", 0.0),
            stereo_width: linear("Stereo width", 1.35, 0.0, 2.0),
            stereo_haas: linear("Stereo Haas", 0.0, 0.0, 20.0).with_unit(" ms"),
            stereo_mono_bass: fraction("Stereo mono bass", 0.85),
            mbcomp_mix: fraction("Multiband comp mix", 0.0),
            mbcomp_amount: fraction("Multiband comp amount", 0.5),
            mbcomp_low: linear("Multiband low gain", 0.0, -12.0, 12.0).with_unit(" dB"),
            mbcomp_mid: linear("Multiband mid gain", 0.0, -12.0, 12.0).with_unit(" dB"),
            mbcomp_high: linear("Multiband high gain", 0.0, -12.0, 12.0).with_unit(" dB"),
            fx_filter_mix: fraction("FX filter mix", 0.0),
            fx_filter_mode: choice(
                "FX filter mode",
                &["Low pass", "Band pass", "High pass", "Notch"],
            ),
            fx_filter_cutoff: FloatParam::new(
                "FX filter cutoff",
                6000.0,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 20000.0,
                    factor: FloatRange::skew_factor(-2.5),
                },
            )
            .with_unit(" Hz"),
            fx_filter_resonance: FloatParam::new(
                "FX filter resonance",
                0.8,
                FloatRange::Skewed {
                    min: 0.5,
                    max: 16.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_unit(" Q"),
            fx_filter_drive: linear("FX filter drive", 1.0, 1.0, 8.0),
        }
    }
}

impl Default for WaveParams {
    fn default() -> Self {
        let table = crate::table::TableStore::default();
        let extra_tables = table.extra_handle();
        let fraction = |name: &str, default: f32| {
            FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(Arc::new(|v| format!("{:.1}%", 100.0 * v)))
                .with_string_to_value(Arc::new(|s| {
                    s.trim()
                        .trim_end_matches('%')
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .map(|v| v / 100.0)
                }))
        };
        let seconds = |name: &str, default: f32| {
            FloatParam::new(
                name,
                default,
                FloatRange::Skewed {
                    min: 0.001,
                    max: 5.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_unit(" s")
        };
        Self {
            oversampling: IntParam::new("Oversampling", 0, IntRange::Linear { min: 0, max: 2 })
                .with_value_to_string(Arc::new(|v| {
                    ["1x", "2x", "4x"][v.clamp(0, 2) as usize].into()
                }))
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
            voices: IntParam::new(
                "Unison voices",
                1,
                IntRange::Linear {
                    min: 1,
                    max: crate::synth::MAX_UNISON as i32,
                },
            ),
            detune: FloatParam::new(
                "Unison detune",
                12.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: 100.0,
                },
            )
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
            filter_mode: choice("Filter mode", crate::filter::MODE_NAMES),
            cutoff: FloatParam::new(
                "Filter cutoff",
                12000.0,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 20000.0,
                    factor: FloatRange::skew_factor(-2.5),
                },
            )
            .with_unit(" Hz"),
            resonance: FloatParam::new(
                "Filter resonance",
                0.707,
                FloatRange::Skewed {
                    min: 0.5,
                    max: 20.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_unit(" Q"),
            mod_mode: choice("Modulation mode", &["Off", "Frequency", "Phase", "Ring"]),
            mod_ratio: FloatParam::new(
                "Modulator ratio",
                1.0,
                FloatRange::Skewed {
                    min: 0.125,
                    max: 8.0,
                    factor: FloatRange::skew_factor(-1.0),
                },
            )
            .with_unit(" x"),
            mod_depth: fraction("Modulation depth", 0.0),
            warp_mode: choice("Phase warp", crate::modulation::WARP_NAMES),
            warp_amount: fraction("Warp amount", 0.0),
            voice_mode: choice("Voice mode", &["Poly", "Mono", "Legato"]),
            glide: FloatParam::new(
                "Portamento",
                0.0,
                FloatRange::Skewed {
                    min: 0.0,
                    max: 2.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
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
            table,
            #[cfg(feature = "editor")]
            live: Arc::default(),
            #[cfg(feature = "editor")]
            preview: Arc::default(),
            #[cfg(feature = "editor")]
            active_notes: Arc::default(),
            osc_b: Default::default(),
            osc_a: Default::default(),
            osc_b_options: Default::default(),
            osc_c: OscillatorBParams {
                enabled: BoolParam::new("Oscillator C enabled", false),
                ..Default::default()
            },
            osc_c_options: Default::default(),
            warp2_mode: choice("Second phase warp", crate::modulation::WARP_NAMES),
            warp2_amount: fraction("Second warp amount", 0.0),
            sub_options: Default::default(),
            noise_pan: bipolar("Noise pan", 0.0),
            filter2: Default::default(),
            routing: Default::default(),
            lfo1_options: Default::default(),
            lfo2_options: Default::default(),
            lfo3: Default::default(),
            lfo4: Default::default(),
            env1: Default::default(),
            env2: Default::default(),
            env3: Default::default(),
            macro1: fraction("Macro 1", 0.0),
            macro2: fraction("Macro 2", 0.0),
            macro3: fraction("Macro 3", 0.0),
            macro4: fraction("Macro 4", 0.0),
            route1_options: Default::default(),
            route2_options: Default::default(),
            route3_options: Default::default(),
            route4_options: Default::default(),
            route5: Default::default(),
            route6: Default::default(),
            route7: Default::default(),
            route8: Default::default(),
            route9: Default::default(),
            route10: Default::default(),
            route11: Default::default(),
            route12: Default::default(),
            route13: Default::default(),
            route14: Default::default(),
            route15: Default::default(),
            route16: Default::default(),
            effects_extra: Default::default(),
            extra_tables,
            shapes: Default::default(),
            preset_identity: Mutex::default(),
            sequence: Default::default(),
            source_a: Default::default(),
            source_b: Default::default(),
            source_c: Default::default(),
            sources: Default::default(),
            effects_extended: Default::default(),
        }
    }
}

impl WaveParams {
    /// Old host states omit the newer controls and fields. Supply their defaults so
    /// loading an old project over an already used instance cannot retain its edits.
    pub fn migrate_legacy_state(state: &mut PluginState) {
        let has_identity = state.fields.contains_key("preset-identity");
        use nih_plug::wrapper::state::ParamValue;

        let defaults = Self::default();
        for (id, ptr, _) in defaults.param_map() {
            state.params.entry(id).or_insert_with(|| {
                // SAFETY: the pointers belong to `defaults`, which is alive for this loop.
                unsafe {
                    match ptr {
                        ParamPtr::FloatParam(p) => ParamValue::F32((*p).default_plain_value()),
                        ParamPtr::IntParam(p) => ParamValue::I32((*p).default_plain_value()),
                        ParamPtr::BoolParam(p) => ParamValue::Bool((*p).default_plain_value()),
                        ParamPtr::EnumParam(p) => ParamValue::I32((*p).default_plain_value()),
                    }
                }
            });
        }
        // Projects saved before sample sources were added must clear any banks
        // left in an already-used plugin instance.
        if !state.fields.contains_key("sample-banks") {
            let mut fields = defaults.serialize_fields();
            if let Some(banks) = fields.remove("sample-banks") {
                state.fields.insert("sample-banks".into(), banks);
            }
        }
        if has_identity {
            return;
        }
        // In particular, clear the preset identity and reset missing LFO curves and
        // wavetable slots. Fields present in the old state remain untouched.
        for (name, value) in defaults.serialize_fields() {
            state.fields.entry(name).or_insert(value);
        }
    }

    pub fn sequence_settings(&self) -> crate::sequencer::Settings {
        #[cfg(feature = "editor")]
        {
            self.sequence.settings(&self.live)
        }
        #[cfg(not(feature = "editor"))]
        {
            self.sequence.settings()
        }
    }

    pub fn effects(&self) -> crate::effects::Settings {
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
        crate::effects::Settings {
            order: value!(effects_extra.order).clamp(0, 5039) as u16,
            distortion_mix: value!(effects_extra.distortion_mix),
            distortion_drive: value!(effects_extra.distortion_drive),
            chorus_mix: value!(effects.chorus_mix),
            chorus_rate: value!(effects.chorus_rate),
            chorus_depth: value!(effects.chorus_depth),
            phaser_mix: value!(effects_extra.phaser_mix),
            phaser_rate: value!(effects_extra.phaser_rate),
            phaser_depth: value!(effects_extra.phaser_depth),
            phaser_feedback: value!(effects_extra.phaser_feedback),
            delay_mix: value!(effects.delay_mix),
            delay_time: value!(effects.delay_time),
            delay_feedback: value!(effects.delay_feedback),
            ping_pong: value!(effects.delay_mode) != 0,
            reverb_mix: value!(effects_extra.reverb_mix),
            reverb_size: value!(effects_extra.reverb_size),
            reverb_damping: value!(effects_extra.reverb_damping),
            eq_mix: value!(effects_extra.eq_mix),
            eq_low: value!(effects_extra.eq_low),
            eq_mid: value!(effects_extra.eq_mid),
            eq_high: value!(effects_extra.eq_high),
            compressor_mix: value!(effects_extra.compressor_mix),
            compressor_threshold: value!(effects_extra.compressor_threshold),
            compressor_ratio: value!(effects_extra.compressor_ratio),
            compressor_attack: value!(effects_extra.compressor_attack),
            compressor_release: value!(effects_extra.compressor_release),
            ext_order: value!(effects_extended.ext_order).clamp(0, 119) as u8,
            ext_pre: value!(effects_extended.ext_route) != 0,
            flanger_mix: value!(effects_extended.flanger_mix),
            flanger_rate: value!(effects_extended.flanger_rate),
            flanger_depth: value!(effects_extended.flanger_depth),
            flanger_feedback: value!(effects_extended.flanger_feedback),
            crusher_mix: value!(effects_extended.crusher_mix),
            crusher_bits: value!(effects_extended.crusher_bits),
            crusher_downsample: value!(effects_extended.crusher_downsample),
            crusher_drive: value!(effects_extended.crusher_drive),
            stereo_mix: value!(effects_extended.stereo_mix),
            stereo_width: value!(effects_extended.stereo_width),
            stereo_haas: value!(effects_extended.stereo_haas),
            stereo_mono_bass: value!(effects_extended.stereo_mono_bass),
            mbcomp_mix: value!(effects_extended.mbcomp_mix),
            mbcomp_amount: value!(effects_extended.mbcomp_amount),
            mbcomp_low: value!(effects_extended.mbcomp_low),
            mbcomp_mid: value!(effects_extended.mbcomp_mid),
            mbcomp_high: value!(effects_extended.mbcomp_high),
            fx_filter_mix: value!(effects_extended.fx_filter_mix),
            fx_filter_mode: value!(effects_extended.fx_filter_mode),
            fx_filter_cutoff: value!(effects_extended.fx_filter_cutoff),
            fx_filter_resonance: value!(effects_extended.fx_filter_resonance),
            fx_filter_drive: value!(effects_extended.fx_filter_drive),
        }
    }

    pub fn oversampling(&self) -> crate::oversample::Factor {
        #[cfg(feature = "editor")]
        let value = self.live.value(&self.oversampling);
        #[cfg(not(feature = "editor"))]
        let value = self.oversampling.value();
        crate::oversample::Factor::from_index(value)
    }

    /// Convenience for non-rendering callers. The audio callback should use
    /// settings_with_shapes with its own previously acquired shape snapshot.
    pub fn settings(&self) -> crate::synth::Settings {
        self.settings_with_shapes(&self.shapes.snapshot())
    }

    /// Construct a bounded, allocation-free render snapshot from parameter
    /// values and the caller's current LFO shape bank.
    pub fn settings_with_shapes(
        &self,
        shapes: &crate::shapes::ShapeBank,
    ) -> crate::synth::Settings {
        macro_rules! source {
            ($field:ident) => {{
                #[cfg(feature = "editor")]
                {
                    self.$field.settings(&self.live)
                }
                #[cfg(not(feature = "editor"))]
                {
                    self.$field.settings()
                }
            }};
        }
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
        macro_rules! oscillator {
            ($base:ident, $options:ident) => {
                crate::synth::OscillatorBSettings {
                    enabled: value!($base.enabled),
                    octave: value!($base.octave),
                    semitone: value!($base.semitone),
                    fine: value!($base.fine),
                    phase: value!($base.phase),
                    level: value!($base.level),
                    pan: value!($base.pan),
                    unison: value!($base.unison).clamp(1, crate::synth::MAX_UNISON as i32) as usize,
                    detune: value!($base.detune),
                    spread: value!($base.spread),
                    table: if value!($options.follow_table) {
                        value!(osc_a.table).clamp(0, 3) as usize
                    } else {
                        value!($options.table).clamp(0, 3) as usize
                    },
                    follow_position: value!($options.follow),
                    position: value!($options.position),
                    random_phase: value!($options.random_phase),
                    blend: value!($options.blend),
                }
            };
        }
        macro_rules! lfo {
            ($base:ident, $options:ident, $index:expr) => {
                crate::matrix::Lfo {
                    shape: if value!($options.custom) {
                        crate::matrix::LfoShape::Points(shapes.lfos[$index])
                    } else {
                        crate::matrix::LfoShape::Builtin(crate::matrix::Wave::from_index(value!(
                            $base.wave
                        )))
                    },
                    rate: if value!($options.sync) {
                        crate::matrix::LfoRate::Sync(crate::matrix::BeatDivision::from_index(
                            value!($options.division),
                        ))
                    } else {
                        crate::matrix::LfoRate::Hz(value!($base.rate))
                    },
                    depth: value!($options.depth),
                    retrigger: crate::matrix::Retrigger::from_index(value!($options.retrigger)),
                }
            };
        }
        macro_rules! envelope {
            ($env:ident) => {
                crate::matrix::Adsr {
                    attack: value!($env.attack),
                    decay: value!($env.decay),
                    sustain: value!($env.sustain),
                    release: value!($env.release),
                    curves: [
                        value!($env.attack_curve),
                        value!($env.decay_curve),
                        value!($env.release_curve),
                    ],
                }
            };
        }
        macro_rules! old_route {
            ($base:ident, $options:ident) => {{
                let source = value!($options.source_v2);
                let target = value!($options.target_v2);
                crate::matrix::Route {
                    source: if source == 0 {
                        crate::matrix::Source::from_index(value!($base.source))
                    } else {
                        crate::matrix::Source::from_v2_index(source - 1)
                    },
                    target: if target == 0 {
                        crate::matrix::Target::from_index(value!($base.target))
                    } else {
                        crate::matrix::Target::from_v2_index(target - 1)
                    },
                    amount: value!($base.amount),
                    polarity: crate::matrix::Polarity::from_index(value!($options.polarity)),
                }
            }};
        }
        macro_rules! route {
            ($base:ident) => {
                crate::matrix::Route {
                    source: crate::matrix::Source::from_v2_index(value!($base.source)),
                    target: crate::matrix::Target::from_v2_index(value!($base.target)),
                    amount: value!($base.amount),
                    polarity: crate::matrix::Polarity::from_index(value!($base.polarity)),
                }
            };
        }
        use crate::filter;
        crate::synth::Settings {
            position: value!(position),
            unison: value!(voices).clamp(1, crate::synth::MAX_UNISON as i32) as usize,
            detune: value!(detune),
            spread: value!(spread),
            phase: value!(phase),
            sub: value!(sub),
            noise: value!(noise),
            level: value!(level),
            modulation: crate::modulation::Settings {
                mode: crate::modulation::Mode::from_index(value!(mod_mode)),
                ratio: value!(mod_ratio),
                depth: value!(mod_depth),
                warp: crate::modulation::Warp::from_index(value!(warp_mode)),
                amount: value!(warp_amount),
            },
            warp2: crate::modulation::WarpSettings {
                mode: crate::modulation::Warp::from_index(value!(warp2_mode)),
                amount: value!(warp2_amount),
            },
            filter: filter::Settings {
                filters: [
                    filter::FilterSettings {
                        mode: filter::Mode::from_index(value!(filter_mode)),
                        cutoff: value!(cutoff),
                        resonance: value!(resonance),
                    },
                    filter::FilterSettings {
                        mode: filter::Mode::from_index(value!(filter2.mode)),
                        cutoff: value!(filter2.cutoff),
                        resonance: value!(filter2.resonance),
                    },
                ],
                routing: filter::Routing {
                    topology: filter::Topology::from_index(value!(routing.mode)),
                    sources: [
                        filter::SourceRoute::from_index(value!(routing.osc_a)),
                        filter::SourceRoute::from_index(value!(routing.osc_b)),
                        filter::SourceRoute::from_index(value!(routing.osc_c)),
                        filter::SourceRoute::from_index(value!(routing.sub)),
                        filter::SourceRoute::from_index(value!(routing.noise)),
                    ],
                },
            },
            matrix: crate::matrix::Settings {
                lfos: [
                    lfo!(lfo1, lfo1_options, 0),
                    lfo!(lfo2, lfo2_options, 1),
                    lfo!(lfo3, lfo3, 2),
                    lfo!(lfo4, lfo4, 3),
                ],
                envelopes: [
                    crate::matrix::Adsr {
                        attack: value!(attack),
                        decay: value!(decay),
                        sustain: value!(sustain),
                        release: value!(release),
                        curves: [
                            value!(env1.attack_curve),
                            value!(env1.decay_curve),
                            value!(env1.release_curve),
                        ],
                    },
                    envelope!(env2),
                    envelope!(env3),
                ],
                macros: [
                    value!(macro1),
                    value!(macro2),
                    value!(macro3),
                    value!(macro4),
                ],
                routes: [
                    old_route!(route1, route1_options),
                    old_route!(route2, route2_options),
                    old_route!(route3, route3_options),
                    old_route!(route4, route4_options),
                    route!(route5),
                    route!(route6),
                    route!(route7),
                    route!(route8),
                    route!(route9),
                    route!(route10),
                    route!(route11),
                    route!(route12),
                    route!(route13),
                    route!(route14),
                    route!(route15),
                    route!(route16),
                ],
            },
            voice_mode: crate::synth::VoiceMode::from_index(value!(voice_mode)),
            glide: value!(glide),
            osc_a: crate::synth::OscillatorExtras {
                enabled: value!(osc_a.enabled),
                octave: value!(osc_a.octave),
                semitone: value!(osc_a.semitone),
                fine: value!(osc_a.fine),
                level: value!(osc_a.level),
                pan: value!(osc_a.pan),
                table: value!(osc_a.table).clamp(0, 3) as usize,
                random_phase: value!(osc_a.random_phase),
                blend: value!(osc_a.blend),
            },
            osc_b: oscillator!(osc_b, osc_b_options),
            osc_c: oscillator!(osc_c, osc_c_options),
            sub_settings: crate::synth::SubSettings {
                shape: crate::synth::SubShape::from_index(value!(sub_options.shape)),
                octave: value!(sub_options.octave),
                phase: value!(sub_options.phase),
                pan: value!(sub_options.pan),
            },
            noise_pan: value!(noise_pan),
            sources: [source!(source_a), source!(source_b), source!(source_c)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn loading_legacy_state_over_a_used_instance_clears_identity_and_new_fields() {
        use nih_plug::wrapper::state::ParamValue;

        let old = WaveParams::default();
        let mut fields = old.serialize_fields();
        fields.retain(|name, _| name == "wavetable");
        let mut legacy = PluginState {
            version: String::new(),
            params: Default::default(),
            fields,
        };
        legacy.params.insert("level".into(), ParamValue::F32(0.43));

        let used = WaveParams::default();
        *used.preset_identity.lock().unwrap() =
            Some(("old".into(), "preset".into(), "Name".into(), vec![], 1, 2));
        let mut curves = used.shapes.snapshot();
        curves.lfos[0].points[1].y = 0.25;
        used.shapes.publish(curves).unwrap();

        crate::Hazeum::filter_state(&mut legacy);
        assert!(matches!(legacy.params.get("level"), Some(ParamValue::F32(v)) if *v == 0.43));
        assert!(matches!(
            legacy.params.get("oc_on"),
            Some(ParamValue::Bool(false))
        ));
        assert!(legacy.fields.contains_key("wavetable-bank"));
        used.deserialize_fields(&legacy.fields);
        assert!(used.preset_identity.lock().unwrap().is_none());
        assert_eq!(used.shapes.snapshot(), crate::shapes::ShapeBank::default());
    }

    #[test]
    fn oscillator_b_remains_immediately_after_the_legacy_parameters() {
        let params = WaveParams::default();
        let map = params.param_map();
        let expected = [
            ("ob_on", 0.0, 0.0, 1.0),
            ("ob_oct", 0.0, -4.0, 4.0),
            ("ob_semi", 0.0, -12.0, 12.0),
            ("ob_fine", 0.0, -100.0, 100.0),
            ("ob_ph", 0.0, 0.0, 1.0),
            ("ob_lvl", 0.2, 0.0, 1.0),
            ("ob_pan", 0.0, -1.0, 1.0),
            ("ob_uni", 1.0, 1.0, 16.0),
            ("ob_det", 12.0, 0.0, 100.0),
            ("ob_spr", 0.5, 0.0, 1.0),
        ];
        for ((id, ptr, _), (expected_id, default, min, max)) in map[47..57].iter().zip(expected) {
            assert_eq!(id, expected_id);
            // SAFETY: the pointers belong to the live `params` instance.
            let values = unsafe {
                [
                    ptr.default_plain_value(),
                    ptr.preview_plain(0.0),
                    ptr.preview_plain(1.0),
                ]
            };
            for (actual, expected) in values.into_iter().zip([default, min, max]) {
                assert!(
                    (actual - expected).abs() < 0.0001,
                    "{id}: {actual} != {expected}"
                );
            }
        }
    }

    #[test]
    fn new_parameters_are_unique_and_have_stable_default_render_settings() {
        let params = WaveParams::default();
        let mut ids = HashSet::new();
        for (id, ptr, _) in params.param_map() {
            assert!(ids.insert(id.clone()), "duplicate parameter {id}");
            // SAFETY: the pointers belong to the live `params` instance.
            let value = unsafe { ptr.default_plain_value() };
            assert!(value.is_finite(), "non-finite default for {id}");
        }
        for id in [
            "oa_on",
            "ob_table",
            "ob_follow-table",
            "oc_on",
            "oc_blend",
            "oc_follow-table",
            "f2_mode",
            "routing_oa",
            "sub_oct",
            "noise_pan",
            "lfo4_custom",
            "env3_release-curve",
            "macro4",
            "route1_source-v2",
            "route16_target",
            "fx_order",
            "fx_compressor-release",
        ] {
            assert!(ids.contains(id), "missing parameter {id}");
        }
        let settings = params.settings_with_shapes(&crate::shapes::ShapeBank::default());
        assert!(settings.osc_a.enabled);
        assert!(!settings.osc_b.enabled && !settings.osc_c.enabled);
        assert_eq!(settings.osc_a.table, 0);
        assert_eq!(settings.osc_b.table, 0);
        assert!(settings.osc_b.follow_position);
        assert_eq!(settings.osc_b.blend, 1.0);
        assert_eq!(settings.filter.filters[0].mode, crate::filter::Mode::Bypass);
        assert_eq!(settings.filter.filters[1].mode, crate::filter::Mode::Bypass);
        assert_eq!(
            settings.filter.routing.sources,
            [crate::filter::SourceRoute::Filter1; 5]
        );
        assert_eq!(settings.matrix.envelopes[0], crate::matrix::Adsr::default());
        assert_eq!(settings.matrix.macros, [0.0; 4]);
        assert!(
            settings
                .matrix
                .routes
                .iter()
                .all(|route| route.amount == 0.0)
        );
        let effects = params.effects();
        assert_eq!(effects.order, 0);
        assert_eq!(effects.distortion_mix, 0.0);
        assert_eq!(effects.reverb_mix, 0.0);
        assert_eq!(effects.compressor_mix, 0.0);
    }

    #[test]
    fn modulation_choice_labels_cover_the_frozen_ordinals() {
        assert_eq!(SOURCE_V2.len(), 17);
        assert_eq!(TARGET_V2.len(), 40);
        assert_eq!(DIVISIONS.len(), 15);
        let sources: HashSet<_> = (0..SOURCE_V2.len())
            .map(|i| format!("{:?}", crate::matrix::Source::from_v2_index(i as i32)))
            .collect();
        let targets: HashSet<_> = (0..TARGET_V2.len())
            .map(|i| format!("{:?}", crate::matrix::Target::from_v2_index(i as i32)))
            .collect();
        assert_eq!(sources.len(), SOURCE_V2.len());
        assert_eq!(targets.len(), TARGET_V2.len());
        assert_eq!(
            crate::matrix::Target::from_v2_index(7),
            crate::matrix::Target::Warp
        );
        assert_eq!(
            crate::matrix::Source::from_v2_index(14),
            crate::matrix::Source::Macro4
        );
    }
}
