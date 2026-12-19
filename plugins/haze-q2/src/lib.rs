// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! HazeQ2 is an independent, multiband stereo parametric equalizer.
#![allow(semicolon_in_expressions_from_non_local_macros)]

pub mod params;

use std::num::NonZeroU32;
use std::sync::Arc;

use dsp::parametric::ParametricEq;
use nih_plug::prelude::*;

use params::Q2Params;

pub const CLAP_ID: &str = "org.haze.q2";

pub struct HazeQ2 {
    params: Arc<Q2Params>,
    eq: Box<ParametricEq>,
    rate: f64,
    output: f32,
    output_target: f32,
    output_step: f32,
    follow: f64,
    energy: [f64; 2],
    auto_gain: f64,
}

impl Default for HazeQ2 {
    fn default() -> Self {
        let params = Arc::new(Q2Params::default());
        let mut result = Self {
            params,
            eq: Box::new(ParametricEq::new(48000.0)),
            rate: 48000.0,
            output: 1.0,
            output_target: 1.0,
            output_step: 1.0 - (-1.0_f64 / 480.0).exp() as f32,
            follow: 1.0 - (-1.0_f64 / 24000.0).exp(),
            energy: [0.0; 2],
            auto_gain: 1.0,
        };
        result.reset();
        result
    }
}

impl HazeQ2 {
    fn apply(&mut self) {
        for (i, band) in self.params.bands.iter().enumerate() {
            self.eq.set_band(i, band.settings());
        }
        self.output_target = 10.0_f32.powf(self.params.output.value() / 20.0);
    }

    fn frame(&mut self, input: [f32; 2], auto: bool) -> [f32; 2] {
        let wet = self.eq.process(input);
        if auto {
            // A slow RMS follower matches programme level without following transients.
            let k = self.follow;
            for (energy, frame) in self.energy.iter_mut().zip([input, wet]) {
                let power = (f64::from(frame[0]).powi(2) + f64::from(frame[1]).powi(2)) * 0.5;
                *energy += k * (power - *energy);
            }
            let target = if self.energy[0] > 1e-9 && self.energy[1] > 1e-9 {
                (self.energy[0] / self.energy[1]).sqrt().clamp(0.2511886432, 3.981071706)
            } else {
                1.0
            };
            self.auto_gain += k * (target - self.auto_gain);
        } else {
            self.energy = [0.0; 2];
            self.auto_gain = 1.0;
        }
        self.output += self.output_step * (self.output_target - self.output);
        let gain = self.output * self.auto_gain as f32;
        [wet[0] * gain, wet[1] * gain]
    }
}

const fn layout(channels: u32) -> AudioIOLayout {
    AudioIOLayout {
        main_input_channels: NonZeroU32::new(channels),
        main_output_channels: NonZeroU32::new(channels),
        ..AudioIOLayout::const_default()
    }
}

impl Plugin for HazeQ2 {
    const NAME: &str = "HazeQ2";
    const VENDOR: &str = "Haze";
    const URL: &str = "";
    const EMAIL: &str = "";
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[layout(2), layout(1)];
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn initialize(&mut self, _: &AudioIOLayout, config: &BufferConfig, _: &mut impl InitContext<Self>) -> bool {
        if !config.sample_rate.is_finite() || !(8000.0..=384000.0).contains(&config.sample_rate) {
            return false;
        }
        self.rate = f64::from(config.sample_rate);
        self.output_step = (1.0 - (-1.0 / (self.rate * 0.01)).exp()) as f32;
        self.follow = 1.0 - (-1.0 / (self.rate * 0.5)).exp();
        self.reset();
        true
    }

    fn reset(&mut self) {
        *self.eq = ParametricEq::new(self.rate);
        self.apply();
        self.eq.snap();
        self.output = self.output_target;
        self.energy = [0.0; 2];
        self.auto_gain = 1.0;
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        _: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        self.apply();
        let auto = self.params.auto_gain.value();
        match buffer.as_slice() {
            [left, right] => {
                for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                    [*l, *r] = self.frame([*l, *r], auto);
                }
            }
            [mono] => {
                for x in mono.iter_mut() {
                    *x = self.frame([*x, *x], auto)[0];
                }
            }
            _ => {}
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for HazeQ2 {
    const CLAP_ID: &str = CLAP_ID;
    const CLAP_DESCRIPTION: Option<&str> = Some("Advanced stereo parametric equalizer");
    const CLAP_MANUAL_URL: Option<&str> = None;
    const CLAP_SUPPORT_URL: Option<&str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Stereo];
}

impl Vst3Plugin for HazeQ2 {
    const VST3_CLASS_ID: [u8; 16] = *b"HazeStudio_Q2_01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
}

#[cfg(not(feature = "linked"))]
nih_export_clap!(HazeQ2);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(HazeQ2);
#[cfg(feature = "linked")]
plugkit::linked_clap_entry!(HazeQ2);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn host_ids_are_unique_and_bands_are_independent() {
        let mut plugin = HazeQ2::default();
        let map = plugin.params.param_map();
        let ids: HashSet<_> = map.iter().map(|(id, _, _)| id).collect();
        assert_eq!(ids.len(), 24 * 8 + 2);
        let hashes: HashSet<_> = ids
            .iter()
            .map(|id| id.bytes().fold(0_u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b))) & 0x7fff_ffff)
            .collect();
        assert_eq!(hashes.len(), ids.len());
        assert!(plugin.frame([0.2, -0.3], false).iter().all(|x| x.is_finite()));
    }

    #[test]
    fn automatic_gain_matches_sustained_programme_level() {
        use dsp::parametric::{Band, Shape};
        let mut plugin = HazeQ2::default();
        plugin.eq.set_band(
            0,
            Band { shape: Shape::LowShelf, frequency: 2000.0, gain_db: 12.0, enabled: true, ..Band::default() },
        );
        plugin.eq.snap();
        let (mut input, mut output) = (0.0_f64, 0.0_f64);
        for i in 0..240_000 {
            let x = (std::f64::consts::TAU * 100.0 * i as f64 / 48000.0).sin() as f32 * 0.1;
            let y = plugin.frame([x, x], true)[0];
            if i >= 216_000 {
                input += f64::from(x).powi(2);
                output += f64::from(y).powi(2);
            }
        }
        let db = 10.0 * (output / input).log10();
        assert!(db.abs() < 0.1, "residual gain {db} dB");
    }
}
