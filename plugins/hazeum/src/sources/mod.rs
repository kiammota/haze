// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Immutable sound sources and their bounded, non-blocking publication to voices.

pub mod acoustic;
pub mod sample;
pub mod granular;
pub mod spectral;
pub mod params;
#[cfg(feature = "editor")]
pub mod import;
mod store;
pub(crate) mod voice;

pub use store::{SourceSnapshot, SourceStore};
pub use params::{SourceParams, MODES};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceMode {
    #[default]
    Wavetable,
    Sample,
    Multisample,
    Granular,
    Spectral,
}

impl SourceMode {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Sample,
            2 => Self::Multisample,
            3 => Self::Granular,
            4 => Self::Spectral,
            _ => Self::Wavetable,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SourceSettings {
    pub mode: SourceMode,
    pub looping: bool,
    pub granular: granular::GranularSettings,
    pub spectral: spectral::SpectralSettings,
}
