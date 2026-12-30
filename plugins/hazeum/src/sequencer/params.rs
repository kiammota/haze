// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::Arc;

use nih_plug::prelude::*;
#[cfg(feature = "editor")]
use plugkit::live::LiveEdits;

use super::{Direction, Mode, Settings, Step, STEPS};

pub const MODES: &[&str] = &["Off", "Arpeggiator", "Clip"];
pub const DIRECTIONS: &[&str] = &["Up", "Down", "Up / down", "Played"];
pub const DIVISIONS: &[&str] = &[
    "1/4",
    "1/8",
    "1/16",
    "1/32",
    "1/4 triplet",
    "1/8 triplet",
    "1/16 triplet",
    "1/64",
];
const BEATS: [f64; 8] = [
    1.0,
    0.5,
    0.25,
    0.125,
    2.0 / 3.0,
    1.0 / 3.0,
    1.0 / 6.0,
    0.0625,
];

fn choice(name: &str, labels: &'static [&'static str], default: i32) -> IntParam {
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

fn percent(name: &str, default: f32, min: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max: 1.0 })
        .with_value_to_string(Arc::new(|v| format!("{:.0}%", v * 100.0)))
        .with_string_to_value(Arc::new(|s| {
            s.trim()
                .trim_end_matches('%')
                .trim()
                .parse::<f32>()
                .ok()
                .map(|v| v / 100.0)
        }))
}

#[derive(Params)]
pub struct StepParams {
    #[id = "on"]
    pub enabled: BoolParam,
    #[id = "pitch"]
    pub pitch: IntParam,
    #[id = "velocity"]
    pub velocity: FloatParam,
    #[id = "gate"]
    pub gate: FloatParam,
}

impl Default for StepParams {
    fn default() -> Self {
        Self {
            enabled: BoolParam::new("Step enabled", true),
            pitch: IntParam::new("Transpose", 0, IntRange::Linear { min: -24, max: 24 })
                .with_unit(" st"),
            velocity: percent("Velocity", 1.0, 0.0),
            gate: percent("Step gate", 1.0, 0.01),
        }
    }
}

#[derive(Params)]
pub struct SequenceParams {
    #[id = "mode"]
    pub mode: IntParam,
    #[id = "direction"]
    pub direction: IntParam,
    #[id = "octaves"]
    pub octaves: IntParam,
    #[id = "division"]
    pub division: IntParam,
    #[id = "gate"]
    pub gate: FloatParam,
    #[id = "swing"]
    pub swing: FloatParam,
    #[id = "length"]
    pub length: IntParam,
    #[nested(id_prefix = "s01", group = "Step 01")]
    pub step01: StepParams,
    #[nested(id_prefix = "s02", group = "Step 02")]
    pub step02: StepParams,
    #[nested(id_prefix = "s03", group = "Step 03")]
    pub step03: StepParams,
    #[nested(id_prefix = "s04", group = "Step 04")]
    pub step04: StepParams,
    #[nested(id_prefix = "s05", group = "Step 05")]
    pub step05: StepParams,
    #[nested(id_prefix = "s06", group = "Step 06")]
    pub step06: StepParams,
    #[nested(id_prefix = "s07", group = "Step 07")]
    pub step07: StepParams,
    #[nested(id_prefix = "s08", group = "Step 08")]
    pub step08: StepParams,
    #[nested(id_prefix = "s09", group = "Step 09")]
    pub step09: StepParams,
    #[nested(id_prefix = "s10", group = "Step 10")]
    pub step10: StepParams,
    #[nested(id_prefix = "s11", group = "Step 11")]
    pub step11: StepParams,
    #[nested(id_prefix = "s12", group = "Step 12")]
    pub step12: StepParams,
    #[nested(id_prefix = "s13", group = "Step 13")]
    pub step13: StepParams,
    #[nested(id_prefix = "s14", group = "Step 14")]
    pub step14: StepParams,
    #[nested(id_prefix = "s15", group = "Step 15")]
    pub step15: StepParams,
    #[nested(id_prefix = "s16", group = "Step 16")]
    pub step16: StepParams,
}

impl Default for SequenceParams {
    fn default() -> Self {
        Self {
            mode: choice("Sequence mode", MODES, 0),
            direction: choice("Direction", DIRECTIONS, 0),
            octaves: IntParam::new("Octaves", 1, IntRange::Linear { min: 1, max: 4 }),
            division: choice("Step division", DIVISIONS, 2),
            gate: percent("Gate", 0.8, 0.01),
            swing: percent("Swing", 0.0, 0.0),
            length: IntParam::new(
                "Clip length",
                8,
                IntRange::Linear {
                    min: 1,
                    max: STEPS as i32,
                },
            ),
            step01: Default::default(),
            step02: Default::default(),
            step03: Default::default(),
            step04: Default::default(),
            step05: Default::default(),
            step06: Default::default(),
            step07: Default::default(),
            step08: Default::default(),
            step09: Default::default(),
            step10: Default::default(),
            step11: Default::default(),
            step12: Default::default(),
            step13: Default::default(),
            step14: Default::default(),
            step15: Default::default(),
            step16: Default::default(),
        }
    }
}

impl SequenceParams {
    fn steps(&self) -> [&StepParams; STEPS] {
        [
            &self.step01,
            &self.step02,
            &self.step03,
            &self.step04,
            &self.step05,
            &self.step06,
            &self.step07,
            &self.step08,
            &self.step09,
            &self.step10,
            &self.step11,
            &self.step12,
            &self.step13,
            &self.step14,
            &self.step15,
            &self.step16,
        ]
    }

    /// Snapshot host values without allocating. Editor gestures are read from
    /// the same live overlay used by the rest of the synthesizer.
    pub fn settings(&self, #[cfg(feature = "editor")] live: &LiveEdits) -> Settings {
        macro_rules! value {
            ($param:expr) => {{
                #[cfg(feature = "editor")]
                {
                    live.value($param)
                }
                #[cfg(not(feature = "editor"))]
                {
                    $param.value()
                }
            }};
        }
        let mode = Mode::from_index(value!(&self.mode));
        if mode == Mode::Off {
            return Settings::default();
        }
        let steps = self.steps().map(|step| Step {
            enabled: value!(&step.enabled),
            semitones: value!(&step.pitch),
            velocity: value!(&step.velocity),
            gate: value!(&step.gate),
        });
        Settings {
            mode,
            direction: match value!(&self.direction) {
                1 => Direction::Down,
                2 => Direction::UpDown,
                3 => Direction::Played,
                _ => Direction::Up,
            },
            octaves: value!(&self.octaves).clamp(1, 4) as usize,
            beats: BEATS[value!(&self.division).clamp(0, BEATS.len() as i32 - 1) as usize],
            gate: value!(&self.gate),
            swing: value!(&self.swing),
            length: value!(&self.length).clamp(1, STEPS as i32) as usize,
            steps,
        }
    }
}
