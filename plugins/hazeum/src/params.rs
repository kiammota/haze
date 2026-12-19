// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::Arc;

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
        }
    }
}
