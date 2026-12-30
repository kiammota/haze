// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Harmonic resynthesis of wavetable frames. FFT analysis runs when the source
//! changes, outside the audio callback. Voices use fixed-size harmonic arrays.

use std::f64::consts::TAU;

use dsp::fft::Fft;
use dsp::wavetable::{Wavetable, TABLE_SIZE};

/// Maximum number of partials retained per frame. The renderer also removes
/// partials above the current output Nyquist frequency.
pub const PARTIALS: usize = 64;

#[derive(Clone, Copy, Debug, Default)]
struct Partial {
    /// Coefficients of cos(h * phase) and sin(h * phase).
    cosine: f32,
    sine: f32,
}

impl Partial {
    fn lerp(self, other: Self, mix: f32) -> Self {
        Self {
            cosine: self.cosine + (other.cosine - self.cosine) * mix,
            sine: self.sine + (other.sine - self.sine) * mix,
        }
    }

    fn scale(self, gain: f32) -> Self {
        Self {
            cosine: self.cosine * gain,
            sine: self.sine * gain,
        }
    }
}

/// Immutable spectral analysis of the source's periodic frames.
#[derive(Clone, Debug)]
pub struct Spectrum {
    frames: Vec<[Partial; PARTIALS]>,
    fingerprint: u64,
}

impl Spectrum {
    /// Analyze a validated wavetable outside the audio thread. DC and harmonics
    /// above `PARTIALS` are intentionally excluded from the oscillator.
    pub fn from_table(table: &Wavetable) -> Self {
        let fft = Fft::new(TABLE_SIZE);
        let (mut real, mut imaginary) = ([0.0; TABLE_SIZE], [0.0; TABLE_SIZE]);
        let mut frames = Vec::with_capacity(table.len());
        // A source fingerprint invalidates per-voice interpolation caches even
        // when a replacement spectrum happens to occupy the same address.
        let mut fingerprint = 0xcbf2_9ce4_8422_2325u64;
        for index in 0..table.len() {
            let Some(frame) = table.frame(index) else {
                continue;
            };
            real.copy_from_slice(frame);
            imaginary.fill(0.0);
            fft.run(&mut real, &mut imaginary);
            let scale = 2.0 / TABLE_SIZE as f32;
            let partials = std::array::from_fn(|h| {
                let harmonic = h + 1;
                Partial {
                    cosine: real[harmonic] * scale,
                    sine: -imaginary[harmonic] * scale,
                }
            });
            for partial in &partials {
                for bits in [partial.cosine.to_bits(), partial.sine.to_bits()] {
                    fingerprint = (fingerprint ^ u64::from(bits)).wrapping_mul(0x100_0000_01b3);
                }
            }
            frames.push(partials);
        }
        Self {
            frames,
            fingerprint,
        }
    }

    fn partial(&self, position: f32, harmonic: f32) -> Partial {
        if self.frames.is_empty() || !(1.0..=PARTIALS as f32).contains(&harmonic) {
            return Partial::default();
        }
        let frame = position * (self.frames.len() - 1) as f32;
        let a = (frame as usize).min(self.frames.len() - 1);
        let b = (a + 1).min(self.frames.len() - 1);
        let frame_mix = frame - a as f32;
        let bin = harmonic - 1.0;
        let low = (bin as usize).min(PARTIALS - 1);
        let high = (low + 1).min(PARTIALS - 1);
        let bin_mix = bin - low as f32;
        let at = |index: usize| self.frames[index][low].lerp(self.frames[index][high], bin_mix);
        at(a).lerp(at(b), frame_mix)
    }
}

/// Controls for spectral resynthesis. Position and phase are normalized cycles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpectralSettings {
    pub position: f32,
    /// Negative values darken the spectrum and positive values brighten it.
    pub tilt: f32,
    /// Remap the source's harmonic envelope toward lower or higher bins.
    pub warp: f32,
    /// Relative stereo phase offset, from mono to a wider image.
    pub width: f32,
    pub phase: f32,
}

impl Default for SpectralSettings {
    fn default() -> Self {
        Self {
            position: 0.0,
            tilt: 0.0,
            warp: 0.0,
            width: 0.0,
            phase: 0.0,
        }
    }
}

fn bounded(value: f32, minimum: f32, maximum: f32) -> f32 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SpectrumKey {
    fingerprint: u64,
    position: f32,
    tilt: f32,
    warp: f32,
}

/// Shared harmonic frame for all unison lanes of an oscillator. Update it at
/// control rate, then advance it exactly once per output sample after rendering
/// all lanes. The short ramp avoids clicks when the spectrum changes.
#[derive(Clone, Copy, Debug)]
pub struct SpectralFrame {
    key: Option<SpectrumKey>,
    from: [Partial; PARTIALS],
    to: [Partial; PARTIALS],
    mix: f32,
    remaining: u8,
}

const TRANSITION_SAMPLES: u8 = 16;

impl Default for SpectralFrame {
    fn default() -> Self {
        Self {
            key: None,
            from: [Partial::default(); PARTIALS],
            to: [Partial::default(); PARTIALS],
            mix: 1.0,
            remaining: 0,
        }
    }
}

impl SpectralFrame {
    /// Prepare a new frame at control rate. The initial frame is immediate.
    pub fn update(&mut self, spectrum: &Spectrum, settings: SpectralSettings) {
        let key = SpectrumKey {
            fingerprint: spectrum.fingerprint,
            position: bounded(settings.position, 0.0, 1.0),
            tilt: bounded(settings.tilt, -1.0, 1.0),
            warp: bounded(settings.warp, -1.0, 1.0),
        };
        if self.key == Some(key) {
            return;
        }
        let initialized = self.key.is_some();
        for i in 0..PARTIALS {
            self.from[i] = self.from[i].lerp(self.to[i], self.mix);
        }
        // Remap the spectral envelope while keeping the output harmonics
        // periodic. At zero warp every bin maps to itself.
        let scale = if key.warp >= 0.0 {
            1.0 + key.warp
        } else {
            1.0 / (1.0 - key.warp)
        };
        self.to = std::array::from_fn(|index| {
            let harmonic = (index + 1) as f32;
            let source = 1.0 + (harmonic - 1.0) * scale;
            let slope = harmonic.sqrt() - 1.0;
            let gain = if key.tilt >= 0.0 {
                1.0 + key.tilt * slope
            } else {
                1.0 / (1.0 - key.tilt * slope)
            };
            spectrum.partial(key.position, source).scale(gain)
        });
        self.key = Some(key);
        if initialized {
            self.mix = 0.0;
            self.remaining = TRANSITION_SAMPLES;
        } else {
            self.from = self.to;
            self.mix = 1.0;
            self.remaining = 0;
        }
    }

    /// Advance the shared interpolation after rendering every lane for one sample.
    pub fn advance(&mut self) {
        if self.remaining > 0 {
            self.remaining -= 1;
            self.mix = 1.0 - f32::from(self.remaining) / f32::from(TRANSITION_SAMPLES);
        }
    }
}

/// A phase accumulator for one spectral oscillator lane.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpectralVoice {
    phase: f64,
}

impl SpectralVoice {
    /// Render one stereo sample using a shared prepared frame. Frequency and
    /// rate are in Hz. Invalid inputs return silence and preserve the phase.
    pub fn next_prepared(
        &mut self,
        frame: &SpectralFrame,
        frequency: f64,
        rate: f64,
        settings: SpectralSettings,
    ) -> [f32; 2] {
        if !frequency.is_finite()
            || !rate.is_finite()
            || frequency <= 0.0
            || rate <= 0.0
            || frequency >= rate * 0.5
        {
            return [0.0; 2];
        }
        let count = ((rate * 0.5 / frequency).ceil() as usize)
            .saturating_sub(1)
            .min(PARTIALS);
        let phase = (self.phase + f64::from(bounded(settings.phase, 0.0, 1.0))).rem_euclid(1.0);
        let width = f64::from(bounded(settings.width, 0.0, 1.0)) * 0.065;
        let partial_step = frequency / rate;
        let left = frame.render(phase - width * 0.5, count, partial_step);
        let right = if width == 0.0 {
            left
        } else {
            frame.render(phase + width * 0.5, count, partial_step)
        };
        self.phase = (self.phase + partial_step).rem_euclid(1.0);
        [left, right]
    }
}

impl SpectralFrame {
    fn render(&self, phase: f64, count: usize, partial_step: f64) -> f32 {
        let (step_sin, step_cos) = (TAU * phase).sin_cos();
        let (mut sine, mut cosine) = (step_sin, step_cos);
        let mut output = 0.0;
        for i in 0..count {
            let partial = if self.mix == 1.0 {
                self.to[i]
            } else {
                self.from[i].lerp(self.to[i], self.mix)
            };
            // Fade the highest partials into Nyquist as pitch changes.
            let harmonic_frequency = (i + 1) as f64 * partial_step;
            let band_gain = ((0.5 - harmonic_frequency) / 0.05).clamp(0.0, 1.0) as f32;
            output += (partial.cosine * cosine as f32 + partial.sine * sine as f32) * band_gain;
            let next_sine = sine * step_cos + cosine * step_sin;
            cosine = cosine * step_cos - sine * step_sin;
            sine = next_sine;
        }
        output
    }
}

#[cfg(test)]
#[path = "spectral_tests.rs"]
mod tests;
