// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::Arc;
use nih_plug::prelude::*;
#[cfg(feature = "editor")]
use plugkit::live::LiveEdits;

use crate::dsp::{Mode, Oversampling, Settings, IDENTITY};

fn choice(name: &str, labels: &'static [&'static str], default: i32) -> IntParam {
    IntParam::new(
        name,
        default,
        IntRange::Linear {
            min: 0,
            max: labels.len() as i32 - 1,
        },
    )
    .with_value_to_string(Arc::new(move |i| {
        labels[i.clamp(0, labels.len() as i32 - 1) as usize].into()
    }))
    .with_string_to_value(Arc::new(move |s| {
        labels
            .iter()
            .position(|v| v.eq_ignore_ascii_case(s.trim()))
            .map(|i| i as i32)
    }))
}

#[derive(Params)]
pub struct SaturationParams {
    #[id = "mode"]
    pub mode: IntParam,
    #[id = "oversampling"]
    pub oversampling: IntParam,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "auto-gain"]
    pub auto_gain: BoolParam,
    #[id = "point-0"]
    pub p0: FloatParam,
    #[id = "point-1"]
    pub p1: FloatParam,
    #[id = "point-2"]
    pub p2: FloatParam,
    #[id = "point-3"]
    pub p3: FloatParam,
    #[id = "point-4"]
    pub p4: FloatParam,
    #[id = "point-5"]
    pub p5: FloatParam,
    #[id = "point-6"]
    pub p6: FloatParam,
    #[id = "point-7"]
    pub p7: FloatParam,
    #[id = "point-8"]
    pub p8: FloatParam,
    #[cfg(feature = "editor")]
    pub live: Arc<LiveEdits>,
}

impl Default for SaturationParams {
    fn default() -> Self {
        let point = |i: usize| {
            FloatParam::new(
                format!("Curve point {}", i + 1),
                IDENTITY[i],
                FloatRange::Linear {
                    min: -1.0,
                    max: 1.0,
                },
            )
        };
        Self {
            mode: choice(
                "Mode",
                &["Soft clip", "Hard clip", "Analog", "Tape", "Tube", "Curve"],
                0,
            ),
            oversampling: choice("Oversampling", &["1x", "2x", "4x"], 1),
            drive: FloatParam::new(
                "Drive",
                0.0,
                FloatRange::Linear {
                    min: -12.0,
                    max: 36.0,
                },
            )
            .with_unit(" dB"),
            mix: FloatParam::new("Dry / wet", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(Arc::new(|v| format!("{:.1}%", v * 100.0)))
                .with_string_to_value(Arc::new(|s| {
                    s.trim()
                        .trim_end_matches('%')
                        .parse::<f32>()
                        .ok()
                        .map(|v| v / 100.0)
                })),
            output: FloatParam::new(
                "Output",
                0.0,
                FloatRange::Linear {
                    min: -24.0,
                    max: 24.0,
                },
            )
            .with_unit(" dB"),
            auto_gain: BoolParam::new("Auto gain", false),
            p0: point(0),
            p1: point(1),
            p2: point(2),
            p3: point(3),
            p4: point(4),
            p5: point(5),
            p6: point(6),
            p7: point(7),
            p8: point(8),
            #[cfg(feature = "editor")]
            live: Arc::default(),
        }
    }
}

impl SaturationParams {
    pub fn settings(&self) -> Settings {
        macro_rules! value {
            ($p:ident) => {{
                #[cfg(feature = "editor")]
                {
                    self.live.value(&self.$p)
                }
                #[cfg(not(feature = "editor"))]
                {
                    self.$p.value()
                }
            }};
        }
        Settings {
            mode: Mode::from_index(value!(mode)),
            oversampling: Oversampling::from_index(value!(oversampling)),
            drive_db: value!(drive),
            mix: value!(mix),
            output_db: value!(output),
            auto_gain: value!(auto_gain),
            curve: [
                value!(p0),
                value!(p1),
                value!(p2),
                value!(p3),
                value!(p4),
                value!(p5),
                value!(p6),
                value!(p7),
                value!(p8),
            ],
        }
    }
}
