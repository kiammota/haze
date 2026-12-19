// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Stable host parameters for the 24 independently routed bands.

use std::sync::Arc;

use dsp::parametric::{Band, MAX_BANDS, Routing, Shape, Slope};
use nih_plug::prelude::*;
#[cfg(feature = "editor")]
use plugkit::live::LiveEdits;

pub const SHAPES: [&str; 8] =
    ["Bell", "Low shelf", "High shelf", "Low cut", "High cut", "Notch", "Band pass", "Tilt shelf"];
pub const ROUTES: [&str; 5] = ["Stereo", "Left", "Right", "Mid", "Side"];
pub const SLOPES: [&str; 4] = ["12 dB/oct", "24 dB/oct", "36 dB/oct", "48 dB/oct"];
pub const FIELDS: [&str; 8] = ["frequency", "gain", "q", "shape", "routing", "slope", "enabled", "solo"];

pub fn id(index: usize, field: &str) -> String {
    format!("band-{:02}-{field}", index + 1)
}

fn choice(name: &str, labels: &'static [&'static str], initial: i32) -> IntParam {
    IntParam::new(name, initial, IntRange::Linear { min: 0, max: labels.len() as i32 - 1 })
        .with_value_to_string(Arc::new(move |i| labels[i.clamp(0, labels.len() as i32 - 1) as usize].into()))
        .with_string_to_value(Arc::new(move |s| {
            labels.iter().position(|v| v.eq_ignore_ascii_case(s.trim())).map(|i| i as i32)
        }))
}

pub struct BandParams {
    pub frequency: FloatParam,
    pub gain: FloatParam,
    pub q: FloatParam,
    pub shape: IntParam,
    pub routing: IntParam,
    pub slope: IntParam,
    pub enabled: BoolParam,
    pub solo: BoolParam,
}

impl BandParams {
    fn new(index: usize) -> Self {
        let name = |field| format!("Band {} {field}", index + 1);
        let frequency = 20.0 * 1000.0_f32.powf((index as f32 + 1.0) / (MAX_BANDS as f32 + 1.0));
        Self {
            frequency: FloatParam::new(
                name("frequency"),
                frequency,
                FloatRange::Skewed { min: 20.0, max: 20000.0, factor: FloatRange::skew_factor(-2.5) },
            )
            .with_unit(" Hz"),
            gain: FloatParam::new(name("gain"), 0.0, FloatRange::Linear { min: -36.0, max: 36.0 }).with_unit(" dB"),
            q: FloatParam::new(
                name("Q"),
                std::f32::consts::FRAC_1_SQRT_2,
                FloatRange::Skewed { min: 0.1, max: 24.0, factor: FloatRange::skew_factor(-2.0) },
            ),
            shape: choice(&name("shape"), &SHAPES, 0),
            routing: choice(&name("routing"), &ROUTES, 0),
            slope: choice(&name("slope"), &SLOPES, 0),
            enabled: BoolParam::new(name("enabled"), false),
            solo: BoolParam::new(name("solo"), false),
        }
    }

    fn pointers(&self) -> [ParamPtr; 8] {
        [
            self.frequency.as_ptr(),
            self.gain.as_ptr(),
            self.q.as_ptr(),
            self.shape.as_ptr(),
            self.routing.as_ptr(),
            self.slope.as_ptr(),
            self.enabled.as_ptr(),
            self.solo.as_ptr(),
        ]
    }
}

pub struct Q2Params {
    pub bands: [BandParams; MAX_BANDS],
    pub output: FloatParam,
    pub auto_gain: BoolParam,
    #[cfg(feature = "editor")]
    pub live: Arc<LiveEdits>,
}

impl Default for Q2Params {
    fn default() -> Self {
        Self {
            bands: std::array::from_fn(BandParams::new),
            output: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -24.0, max: 24.0 }).with_unit(" dB"),
            auto_gain: BoolParam::new("Auto gain", false),
            #[cfg(feature = "editor")]
            live: Arc::default(),
        }
    }
}

impl Q2Params {
    pub fn band(&self, index: usize) -> Band {
        let b = &self.bands[index];
        macro_rules! value {
            ($p:ident) => {{
                #[cfg(feature = "editor")]
                {
                    self.live.value(&b.$p)
                }
                #[cfg(not(feature = "editor"))]
                {
                    b.$p.value()
                }
            }};
        }
        Band {
            frequency: f64::from(value!(frequency)),
            gain_db: f64::from(value!(gain)),
            q: f64::from(value!(q)),
            shape: [
                Shape::Bell,
                Shape::LowShelf,
                Shape::HighShelf,
                Shape::LowCut,
                Shape::HighCut,
                Shape::Notch,
                Shape::BandPass,
                Shape::TiltShelf,
            ][value!(shape).clamp(0, 7) as usize],
            routing: [Routing::Stereo, Routing::Left, Routing::Right, Routing::Mid, Routing::Side]
                [value!(routing).clamp(0, 4) as usize],
            slope: [Slope::Db12, Slope::Db24, Slope::Db36, Slope::Db48][value!(slope).clamp(0, 3) as usize],
            enabled: value!(enabled),
            solo: value!(solo),
        }
    }

    pub fn output_db(&self) -> f32 {
        #[cfg(feature = "editor")]
        {
            self.live.value(&self.output)
        }
        #[cfg(not(feature = "editor"))]
        {
            self.output.value()
        }
    }

    pub fn auto_gain(&self) -> bool {
        #[cfg(feature = "editor")]
        {
            self.live.value(&self.auto_gain)
        }
        #[cfg(not(feature = "editor"))]
        {
            self.auto_gain.value()
        }
    }
}

// The fields remain in the owning Params object for the lifetime of every pointer.
unsafe impl Params for Q2Params {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        let mut result = Vec::with_capacity(MAX_BANDS * FIELDS.len() + 2);
        for (i, band) in self.bands.iter().enumerate() {
            for (field, ptr) in FIELDS.into_iter().zip(band.pointers()) {
                result.push((id(i, field), ptr, format!("Band {}", i + 1)));
            }
        }
        result.push(("output".into(), self.output.as_ptr(), String::new()));
        result.push(("auto-gain".into(), self.auto_gain.as_ptr(), String::new()));
        result
    }
}
