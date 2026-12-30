// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Stable host parameters for the 24 independently routed bands.

use std::sync::Arc;

use dsp::parametric::{Band, BandDynamics, MAX_BANDS, Routing, Shape, Slope};
use dsp::spectral::{Mode as SpectralMode, Settings as SpectralSettings};
use nih_plug::prelude::*;
#[cfg(feature = "editor")]
use plugkit::live::LiveEdits;

pub const SHAPES: [&str; 8] = [
    "Bell",
    "Low shelf",
    "High shelf",
    "Low cut",
    "High cut",
    "Notch",
    "Band pass",
    "Tilt shelf",
];
pub const ROUTES: [&str; 5] = ["Stereo", "Left", "Right", "Mid", "Side"];
pub const SLOPES: [&str; 4] = ["12 dB/oct", "24 dB/oct", "36 dB/oct", "48 dB/oct"];
pub const FIELDS: [&str; 8] = [
    "frequency",
    "gain",
    "q",
    "shape",
    "routing",
    "slope",
    "enabled",
    "solo",
];
pub const DYNAMIC_FIELDS: [&str; 6] = [
    "dynamic-enabled",
    "dynamic-threshold",
    "dynamic-range",
    "dynamic-ratio",
    "dynamic-attack",
    "dynamic-release",
];
pub const SPECTRAL_IDS: [&str; 11] = [
    "spectral-enabled",
    "spectral-mode",
    "spectral-threshold",
    "spectral-range",
    "spectral-ratio",
    "spectral-attack",
    "spectral-release",
    "spectral-low",
    "spectral-high",
    "spectral-smoothing",
    "spectral-sidechain",
];
pub const SPECTRAL_MODES: [&str; 2] = ["Downward", "Upward"];

pub fn id(index: usize, field: &str) -> String {
    format!("band-{:02}-{field}", index + 1)
}

fn choice(name: &str, labels: &'static [&'static str], initial: i32) -> IntParam {
    IntParam::new(
        name,
        initial,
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

pub struct BandParams {
    pub frequency: FloatParam,
    pub gain: FloatParam,
    pub q: FloatParam,
    pub shape: IntParam,
    pub routing: IntParam,
    pub slope: IntParam,
    pub enabled: BoolParam,
    pub solo: BoolParam,
    pub dynamic_enabled: BoolParam,
    pub dynamic_threshold: FloatParam,
    pub dynamic_range: FloatParam,
    pub dynamic_ratio: FloatParam,
    pub dynamic_attack: FloatParam,
    pub dynamic_release: FloatParam,
}

impl BandParams {
    fn new(index: usize) -> Self {
        let name = |field| format!("Band {} {field}", index + 1);
        let frequency = 20.0 * 1000.0_f32.powf((index as f32 + 1.0) / (MAX_BANDS as f32 + 1.0));
        Self {
            frequency: FloatParam::new(
                name("frequency"),
                frequency,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 20000.0,
                    factor: FloatRange::skew_factor(-2.5),
                },
            )
            .with_unit(" Hz"),
            gain: FloatParam::new(
                name("gain"),
                0.0,
                FloatRange::Linear {
                    min: -36.0,
                    max: 36.0,
                },
            )
            .with_unit(" dB"),
            q: FloatParam::new(
                name("Q"),
                std::f32::consts::FRAC_1_SQRT_2,
                FloatRange::Skewed {
                    min: 0.1,
                    max: 24.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            ),
            shape: choice(&name("shape"), &SHAPES, 0),
            routing: choice(&name("routing"), &ROUTES, 0),
            slope: choice(&name("slope"), &SLOPES, 0),
            enabled: BoolParam::new(name("enabled"), false),
            solo: BoolParam::new(name("solo"), false),
            dynamic_enabled: BoolParam::new(name("dynamics enabled"), false),
            dynamic_threshold: FloatParam::new(
                name("dynamics threshold"),
                -18.0,
                FloatRange::Linear {
                    min: -100.0,
                    max: 0.0,
                },
            )
            .with_unit(" dB"),
            dynamic_range: FloatParam::new(
                name("dynamics range"),
                -12.0,
                FloatRange::Linear {
                    min: -36.0,
                    max: 36.0,
                },
            )
            .with_unit(" dB"),
            dynamic_ratio: FloatParam::new(
                name("dynamics ratio"),
                4.0,
                FloatRange::Skewed {
                    min: 1.0,
                    max: 20.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_unit(":1"),
            dynamic_attack: FloatParam::new(
                name("dynamics attack"),
                10.0,
                FloatRange::Skewed {
                    min: 0.1,
                    max: 2000.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_unit(" ms"),
            dynamic_release: FloatParam::new(
                name("dynamics release"),
                100.0,
                FloatRange::Skewed {
                    min: 1.0,
                    max: 5000.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_unit(" ms"),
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

    fn dynamic_pointers(&self) -> [ParamPtr; 6] {
        [
            self.dynamic_enabled.as_ptr(),
            self.dynamic_threshold.as_ptr(),
            self.dynamic_range.as_ptr(),
            self.dynamic_ratio.as_ptr(),
            self.dynamic_attack.as_ptr(),
            self.dynamic_release.as_ptr(),
        ]
    }
}

pub struct Q2Params {
    pub bands: [BandParams; MAX_BANDS],
    pub output: FloatParam,
    pub auto_gain: BoolParam,
    pub dynamic_sidechain: BoolParam,
    pub linear_phase: BoolParam,
    pub spectral: SpectralParams,
    #[cfg(feature = "editor")]
    pub live: Arc<LiveEdits>,
}

impl Default for Q2Params {
    fn default() -> Self {
        Self {
            bands: std::array::from_fn(BandParams::new),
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
            dynamic_sidechain: BoolParam::new("Band dynamics external sidechain", false),
            linear_phase: BoolParam::new("Linear phase", false),
            spectral: SpectralParams::default(),
            #[cfg(feature = "editor")]
            live: Arc::default(),
        }
    }
}

pub struct SpectralParams {
    pub enabled: BoolParam,
    pub mode: IntParam,
    pub threshold: FloatParam,
    pub range: FloatParam,
    pub ratio: FloatParam,
    pub attack: FloatParam,
    pub release: FloatParam,
    pub low: FloatParam,
    pub high: FloatParam,
    pub smoothing: FloatParam,
    pub sidechain: BoolParam,
}

impl Default for SpectralParams {
    fn default() -> Self {
        let linear = |name, value, min, max, unit| {
            FloatParam::new(name, value, FloatRange::Linear { min, max }).with_unit(unit)
        };
        let log = |name, value, min, max, unit| {
            FloatParam::new(
                name,
                value,
                FloatRange::Skewed {
                    min,
                    max,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_unit(unit)
        };
        Self {
            enabled: BoolParam::new("Spectral dynamics", false),
            mode: choice("Spectral mode", &SPECTRAL_MODES, 0),
            threshold: linear("Spectral threshold", -18.0, -100.0, 0.0, " dB"),
            range: linear("Spectral range", 12.0, 0.0, 48.0, " dB"),
            ratio: log("Spectral ratio", 4.0, 1.0, 20.0, ":1"),
            attack: log("Spectral attack", 10.0, 0.1, 2000.0, " ms"),
            release: log("Spectral release", 100.0, 1.0, 5000.0, " ms"),
            low: log("Spectral low frequency", 20.0, 20.0, 20000.0, " Hz"),
            high: log("Spectral high frequency", 20000.0, 20.0, 20000.0, " Hz"),
            smoothing: linear("Spectral smoothing", 0.01, 0.0, 0.25, ""),
            sidechain: BoolParam::new("Spectral external sidechain", false),
        }
    }
}

impl SpectralParams {
    fn pointers(&self) -> [ParamPtr; 11] {
        [
            self.enabled.as_ptr(),
            self.mode.as_ptr(),
            self.threshold.as_ptr(),
            self.range.as_ptr(),
            self.ratio.as_ptr(),
            self.attack.as_ptr(),
            self.release.as_ptr(),
            self.low.as_ptr(),
            self.high.as_ptr(),
            self.smoothing.as_ptr(),
            self.sidechain.as_ptr(),
        ]
    }
}

impl Q2Params {
    pub fn linear_phase(&self) -> bool {
        #[cfg(feature = "editor")]
        {
            self.live.value(&self.linear_phase)
        }
        #[cfg(not(feature = "editor"))]
        {
            self.linear_phase.value()
        }
    }

    pub fn dynamics(&self, index: usize) -> BandDynamics {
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
        BandDynamics {
            enabled: value!(dynamic_enabled),
            threshold_db: f64::from(value!(dynamic_threshold)),
            range_db: f64::from(value!(dynamic_range)),
            ratio: f64::from(value!(dynamic_ratio)),
            attack_ms: f64::from(value!(dynamic_attack)),
            release_ms: f64::from(value!(dynamic_release)),
        }
    }

    pub fn dynamic_sidechain(&self) -> bool {
        #[cfg(feature = "editor")]
        {
            self.live.value(&self.dynamic_sidechain)
        }
        #[cfg(not(feature = "editor"))]
        {
            self.dynamic_sidechain.value()
        }
    }

    pub fn spectral_settings(&self) -> (SpectralSettings, bool) {
        let s = &self.spectral;
        macro_rules! value {
            ($p:ident) => {{
                #[cfg(feature = "editor")]
                {
                    self.live.value(&s.$p)
                }
                #[cfg(not(feature = "editor"))]
                {
                    s.$p.value()
                }
            }};
        }
        (
            SpectralSettings {
                enabled: value!(enabled),
                mode: if value!(mode) == 0 {
                    SpectralMode::Downward
                } else {
                    SpectralMode::Upward
                },
                threshold_db: value!(threshold),
                range_db: value!(range),
                ratio: value!(ratio),
                attack_ms: value!(attack),
                release_ms: value!(release),
                low_hz: value!(low),
                high_hz: value!(high),
                smoothing: value!(smoothing),
            },
            value!(sidechain),
        )
    }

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
            routing: [
                Routing::Stereo,
                Routing::Left,
                Routing::Right,
                Routing::Mid,
                Routing::Side,
            ][value!(routing).clamp(0, 4) as usize],
            slope: [Slope::Db12, Slope::Db24, Slope::Db36, Slope::Db48]
                [value!(slope).clamp(0, 3) as usize],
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
        let mut result = Vec::with_capacity(
            MAX_BANDS * (FIELDS.len() + DYNAMIC_FIELDS.len()) + 4 + SPECTRAL_IDS.len(),
        );
        for (i, band) in self.bands.iter().enumerate() {
            for (field, ptr) in FIELDS.into_iter().zip(band.pointers()) {
                result.push((id(i, field), ptr, format!("Band {}", i + 1)));
            }
        }
        result.push(("output".into(), self.output.as_ptr(), String::new()));
        result.push(("auto-gain".into(), self.auto_gain.as_ptr(), String::new()));
        for (id, ptr) in SPECTRAL_IDS.into_iter().zip(self.spectral.pointers()) {
            result.push((id.into(), ptr, "Spectral dynamics".into()));
        }
        for (i, band) in self.bands.iter().enumerate() {
            for (field, ptr) in DYNAMIC_FIELDS.into_iter().zip(band.dynamic_pointers()) {
                result.push((id(i, field), ptr, format!("Band {} dynamics", i + 1)));
            }
        }
        result.push((
            "dynamic-sidechain".into(),
            self.dynamic_sidechain.as_ptr(),
            "Band dynamics".into(),
        ));
        result.push((
            "linear-phase".into(),
            self.linear_phase.as_ptr(),
            String::new(),
        ));
        result
    }
}
