// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Alternative oscillator sources. Voice state is fixed-size and owns no PCM.

use super::granular::GranularVoice;
use super::sample::{SampleBank, SampleVoice};
use super::spectral::{SpectralFrame, SpectralVoice, Spectrum};
use super::{SourceMode, SourceSettings};
use crate::synth::MAX_UNISON;

const SOURCE_FADE: u8 = 32;

#[derive(Clone, Copy)]
pub(crate) struct SourceContext<'a> {
    pub settings: SourceSettings,
    pub bank: Option<&'a SampleBank>,
    pub spectrum: Option<&'a Spectrum>,
    pub revision: u64,
    pub key: u8,
    pub velocity: f32,
    pub rate: f64,
}

#[derive(Clone, Copy, Default)]
#[allow(clippy::large_enum_variant)] // Fixed-size grain storage keeps note starts allocation-free.
enum Lane {
    #[default]
    Empty,
    Silent,
    Sample {
        voice: SampleVoice,
        reference_hz: f64,
        rate: f64,
    },
    Granular {
        voice: GranularVoice,
        reference_hz: f64,
        rate: f64,
    },
    Spectral(SpectralVoice),
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SourceOsc {
    mode: SourceMode,
    revision: u64,
    /// Cache the selected zone while a legato voice changes keys or velocity.
    mapping: Option<(u8, u32, Option<usize>)>,
    lanes: [Lane; MAX_UNISON + 1],
    frame: SpectralFrame,
    last: [f32; 2],
    fade_from: [f32; 2],
    fade_remaining: u8,
}

impl SourceOsc {
    /// Update controls at the voice control rate, and reset cursors only when
    /// the source itself or its mode changed.
    pub fn prepare(&mut self, context: SourceContext<'_>, position: f32) {
        let source_changed =
            self.mode != context.settings.mode || self.revision != context.revision;
        let mut zone_changed = false;
        if matches!(
            context.settings.mode,
            SourceMode::Multisample | SourceMode::Granular
        ) {
            let key = (context.key, context.velocity.to_bits());
            if source_changed
                || self
                    .mapping
                    .is_none_or(|(note, velocity, _)| (note, velocity) != key)
            {
                let zone = context
                    .bank
                    .and_then(|bank| bank.zone_index(context.key, context.velocity));
                zone_changed = self
                    .mapping
                    .is_some_and(|(_, _, old_zone)| old_zone != zone);
                self.mapping = Some((key.0, key.1, zone));
            }
        } else {
            self.mapping = None;
        }
        if source_changed || zone_changed {
            self.mode = context.settings.mode;
            self.revision = context.revision;
            self.lanes = [Lane::Empty; MAX_UNISON + 1];
            self.frame = SpectralFrame::default();
            self.fade_from = self.last;
            self.fade_remaining = SOURCE_FADE;
        }
        if self.mode == SourceMode::Spectral
            && let Some(spectrum) = context.spectrum
        {
            let settings = super::spectral::SpectralSettings {
                position,
                ..context.settings.spectral
            };
            self.frame.update(spectrum, settings);
        }
    }

    fn start(context: SourceContext<'_>, position: f32) -> Lane {
        let reference_hz = 440.0 * 2.0_f64.powf((f64::from(context.key) - 69.0) / 12.0);
        let rate = context.rate;
        match context.settings.mode {
            SourceMode::Sample | SourceMode::Multisample => {
                let Some(bank) = context.bank else {
                    return Lane::Silent;
                };
                let voice = if context.settings.mode == SourceMode::Sample {
                    SampleVoice::start_first(bank, context.key, context.velocity, rate)
                } else {
                    SampleVoice::start(bank, context.key, context.velocity, rate)
                };
                let Some(mut voice) = voice else {
                    return Lane::Silent;
                };
                voice.set_position(bank, position);
                Lane::Sample {
                    voice,
                    reference_hz,
                    rate,
                }
            }
            SourceMode::Granular => {
                let Some(bank) = context.bank else {
                    return Lane::Silent;
                };
                GranularVoice::start(bank, context.key, context.velocity, rate).map_or(
                    Lane::Silent,
                    |voice| Lane::Granular {
                        voice,
                        reference_hz,
                        rate,
                    },
                )
            }
            SourceMode::Spectral => Lane::Spectral(SpectralVoice::default()),
            SourceMode::Wavetable => Lane::Silent,
        }
    }

    pub fn sample(
        &mut self,
        lane: usize,
        context: SourceContext<'_>,
        frequency: f64,
        position: f32,
    ) -> [f32; 2] {
        if matches!(self.lanes[lane], Lane::Empty) {
            self.lanes[lane] = Self::start(context, position);
        }
        match &mut self.lanes[lane] {
            Lane::Empty | Lane::Silent => [0.0; 2],
            Lane::Sample {
                voice,
                reference_hz,
                rate,
            } => {
                let Some(bank) = context.bank else {
                    return [0.0; 2];
                };
                if *rate != context.rate {
                    if voice.set_output_rate(context.rate) {
                        *rate = context.rate;
                    } else {
                        return [0.0; 2];
                    }
                }
                voice.next_ratio(bank, frequency / *reference_hz, context.settings.looping)
            }
            Lane::Granular {
                voice,
                reference_hz,
                rate,
            } => {
                let Some(bank) = context.bank else {
                    return [0.0; 2];
                };
                // The granular cursor is expressed in seconds, independently
                // of the host's oversampling factor.
                if *rate != context.rate {
                    voice.set_output_rate(context.rate);
                    *rate = context.rate;
                }
                let settings = super::granular::GranularSettings {
                    position,
                    ..context.settings.granular
                };
                voice.next_ratio(bank, frequency / *reference_hz, settings)
            }
            Lane::Spectral(voice) => {
                let settings = super::spectral::SpectralSettings {
                    position,
                    ..context.settings.spectral
                };
                voice.next_prepared(&self.frame, frequency, context.rate, settings)
            }
        }
    }

    /// Advance the shared spectral frame once, after all unison lanes.
    pub fn advance(&mut self) {
        if self.mode == SourceMode::Spectral {
            self.frame.advance();
        }
    }

    /// Smooth source and mode changes without retaining or freeing old PCM on
    /// the callback. The last output sample anchors a short transition.
    pub fn finish(&mut self, mut output: [f32; 2]) -> [f32; 2] {
        if self.fade_remaining > 0 {
            let mix = 1.0 - f32::from(self.fade_remaining) / f32::from(SOURCE_FADE);
            for (sample, previous) in output.iter_mut().zip(self.fade_from) {
                *sample = previous + (*sample - previous) * mix;
            }
            self.fade_remaining -= 1;
        }
        self.last = output;
        output
    }
}
