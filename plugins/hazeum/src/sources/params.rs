// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Host parameters for each oscillator's source mode.

use std::sync::Arc;

use nih_plug::prelude::*;
#[cfg(feature = "editor")]
use plugkit::live::LiveEdits;

use super::{granular::GranularSettings, spectral::SpectralSettings, SourceMode, SourceSettings};

pub const MODES: &[&str] = &["Wavetable", "Sample", "Multisample", "Granular", "Spectral"];

fn mode() -> IntParam {
    IntParam::new("Source mode", 0, IntRange::Linear { min: 0, max: 4 })
        .with_value_to_string(Arc::new(|v| MODES[v.clamp(0, 4) as usize].into()))
        .with_string_to_value(Arc::new(|s| {
            MODES
                .iter()
                .position(|v| v.eq_ignore_ascii_case(s.trim()))
                .map(|v| v as i32)
        }))
}

fn range(name: &str, default: f32, min: f32, max: f32, unit: &'static str) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max }).with_unit(unit)
}

#[derive(Params)]
pub struct SourceParams {
    #[id = "mode"]
    pub mode: IntParam,
    #[id = "loop"]
    pub looping: BoolParam,
    #[id = "size"]
    pub grain_size: FloatParam,
    #[id = "density"]
    pub density: FloatParam,
    #[id = "jitter"]
    pub jitter: FloatParam,
    #[id = "spread"]
    pub spread: FloatParam,
    #[id = "speed"]
    pub speed: FloatParam,
    #[id = "tilt"]
    pub tilt: FloatParam,
    #[id = "warp"]
    pub warp: FloatParam,
    #[id = "width"]
    pub width: FloatParam,
    #[id = "phase"]
    pub phase: FloatParam,
}

impl Default for SourceParams {
    fn default() -> Self {
        Self {
            mode: mode(),
            looping: BoolParam::new("Loop sample", false),
            grain_size: range("Grain size", 0.05, 0.01, 0.2, " s"),
            density: range("Grain density", 20.0, 1.0, 100.0, " Hz"),
            jitter: range("Grain jitter", 0.0, 0.0, 1.0, ""),
            spread: range("Grain stereo spread", 0.0, 0.0, 1.0, ""),
            speed: range("Grain scan speed", 1.0, -2.0, 2.0, ""),
            tilt: range("Spectral tilt", 0.0, -1.0, 1.0, ""),
            warp: range("Spectral warp", 0.0, -1.0, 1.0, ""),
            width: range("Spectral width", 0.0, 0.0, 1.0, ""),
            phase: range("Spectral phase", 0.0, 0.0, 1.0, ""),
        }
    }
}

impl SourceParams {
    /// Read host values without allocating. The oscillator's frame position
    /// is supplied separately so the same modulation works across modes.
    pub fn settings(&self, #[cfg(feature = "editor")] live: &LiveEdits) -> SourceSettings {
        macro_rules! value {
            ($field:ident) => {{
                #[cfg(feature = "editor")]
                {
                    live.value(&self.$field)
                }
                #[cfg(not(feature = "editor"))]
                {
                    self.$field.value()
                }
            }};
        }
        SourceSettings {
            mode: SourceMode::from_index(value!(mode)),
            looping: value!(looping),
            granular: GranularSettings {
                position: 0.0,
                size_seconds: value!(grain_size),
                density_hz: value!(density),
                jitter: value!(jitter),
                spread: value!(spread),
                speed: value!(speed),
                looping: value!(looping),
            },
            spectral: SpectralSettings {
                position: 0.0,
                tilt: value!(tilt),
                warp: value!(warp),
                width: value!(width),
                phase: value!(phase),
            },
        }
    }
}
