// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Periodic, band-limited wavetable banks. Build or edit banks off the audio thread, then share
//! an immutable bank with the voice renderer. Reading a bank never allocates or takes a lock.

use std::sync::Arc;

use crate::fft::Fft;

/// Samples per period in the playback tables.
pub const TABLE_SIZE: usize = 1024;
/// Maximum number of frames accepted in a bank.
pub const MAX_FRAMES: usize = 256;
const LEVELS: usize = 10;
const MAX_SOURCE_SAMPLES: usize = 65536;
// Floating-point audio can exceed unity. Leave generous headroom while rejecting
// values that could overflow the FFT or send extreme levels into the audio path.
pub const MAX_SOURCE_AMPLITUDE: f32 = 16.0;

/// Invalid source data for a wavetable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    EmptyBank,
    TooManyFrames,
    InvalidFrameLength,
    NonFiniteSample,
    SampleOutOfRange,
    FrameOutOfRange,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Self::EmptyBank => "the bank has no frames",
                Self::TooManyFrames => "the bank has too many frames",
                Self::InvalidFrameLength => "invalid frame length",
                Self::NonFiniteSample => "the frame contains a non-finite sample",
                Self::SampleOutOfRange =>
                    "the frame contains a sample outside the supported amplitude range",
                Self::FrameOutOfRange => "frame index out of range",
            }
        )
    }
}

impl std::error::Error for Error {}

#[derive(Clone)]
struct Frame {
    /// The source period, resampled to the bank's fixed size.
    source: Box<[f32]>,
    /// Successively band-limited periods, from one to 512 harmonics.
    levels: Vec<Box<[f32]>>,
}

/// Resample a periodic source. Downsampling uses a windowed low-pass filter so that
/// frequencies above the destination Nyquist do not fold into the source frame.
fn resample_period(samples: &[f32]) -> Box<[f32]> {
    if samples.len() <= TABLE_SIZE {
        return (0..TABLE_SIZE)
            .map(|i| {
                let x = i as f64 * samples.len() as f64 / TABLE_SIZE as f64;
                let a = (x as usize).min(samples.len() - 1);
                let k = (x - a as f64) as f32;
                samples[a] * (1.0 - k) + samples[(a + 1) % samples.len()] * k
            })
            .collect();
    }

    use std::f64::consts::PI;
    // Leave a transition band below the new Nyquist. Cache the kernels by fractional
    // phase for this offline conversion; integer-ratio sources need only one kernel.
    let cutoff = 0.45 * TABLE_SIZE as f64 / samples.len() as f64;
    let radius = (8.0 / cutoff).ceil() as isize;
    let mut kernels: Vec<Option<Vec<f64>>> = vec![None; TABLE_SIZE];
    (0..TABLE_SIZE)
        .map(|i| {
            let numerator = i * samples.len();
            let center = numerator / TABLE_SIZE;
            let phase = numerator % TABLE_SIZE;
            let weights = kernels[phase].get_or_insert_with(|| {
                let fraction = phase as f64 / TABLE_SIZE as f64;
                let mut weights: Vec<f64> = (-radius..=radius)
                    .map(|offset| {
                        let d = offset as f64 - fraction;
                        if d.abs() >= radius as f64 {
                            return 0.0;
                        }
                        let sinc = if d.abs() < 1e-12 {
                            2.0 * cutoff
                        } else {
                            (2.0 * PI * cutoff * d).sin() / (PI * d)
                        };
                        let a = PI * d / radius as f64;
                        sinc * (0.42 + 0.5 * a.cos() + 0.08 * (2.0 * a).cos())
                    })
                    .collect();
                let sum: f64 = weights.iter().sum();
                for w in &mut weights {
                    *w /= sum;
                }
                weights
            });
            weights
                .iter()
                .enumerate()
                .map(|(k, &w)| {
                    let offset = k as isize - radius;
                    let index =
                        (center as isize + offset).rem_euclid(samples.len() as isize) as usize;
                    f64::from(samples[index]) * w
                })
                .sum::<f64>() as f32
        })
        .collect()
}

impl Frame {
    fn new(samples: &[f32], fft: &Fft) -> Result<Self, Error> {
        if !(2..=MAX_SOURCE_SAMPLES).contains(&samples.len()) {
            return Err(Error::InvalidFrameLength);
        }
        if samples.iter().any(|x| !x.is_finite()) {
            return Err(Error::NonFiniteSample);
        }
        if samples.iter().any(|x| x.abs() > MAX_SOURCE_AMPLITUDE) {
            return Err(Error::SampleOutOfRange);
        }
        let source = resample_period(samples);
        let mut real = source.to_vec();
        let mut imag = vec![0.0; TABLE_SIZE];
        fft.run(&mut real, &mut imag);
        let mut levels = Vec::with_capacity(LEVELS);
        for level in 0..LEVELS {
            let harmonics = 1usize << level;
            let (mut r, mut i) = (real.clone(), imag.clone());
            for bin in harmonics + 1..TABLE_SIZE - harmonics {
                r[bin] = 0.0;
                i[bin] = 0.0;
            }
            fft.inverse(&mut r, &mut i);
            levels.push(r.into_boxed_slice());
        }
        Ok(Self { source, levels })
    }
}

/// A sequence of periodic frames. Construction and edits perform FFTs and belong off the audio thread.
#[derive(Clone)]
pub struct Wavetable {
    frames: Vec<Arc<Frame>>,
}

impl Wavetable {
    /// Build a bank from one period per slice. Values retain their original scale.
    pub fn from_frames(frames: &[&[f32]]) -> Result<Self, Error> {
        if frames.is_empty() {
            return Err(Error::EmptyBank);
        }
        if frames.len() > MAX_FRAMES {
            return Err(Error::TooManyFrames);
        }
        let fft = Fft::new(TABLE_SIZE);
        let frames = frames
            .iter()
            .map(|samples| Frame::new(samples, &fft).map(Arc::new))
            .collect::<Result<_, _>>()?;
        Ok(Self { frames })
    }

    /// Split an imported recording into consecutive periods of exactly frame_len samples.
    pub fn from_samples(samples: &[f32], frame_len: usize) -> Result<Self, Error> {
        if !(2..=MAX_SOURCE_SAMPLES).contains(&frame_len)
            || !samples.len().is_multiple_of(frame_len)
        {
            return Err(Error::InvalidFrameLength);
        }
        if samples.len() / frame_len > MAX_FRAMES {
            return Err(Error::TooManyFrames);
        }
        let frames: Vec<_> = samples.chunks_exact(frame_len).collect();
        Self::from_frames(&frames)
    }

    /// Number of frames, always at least one.
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// The source period for editing or persistence.
    pub fn frame(&self, index: usize) -> Option<&[f32]> {
        self.frames.get(index).map(|f| f.source.as_ref())
    }

    /// Replace one period, rebuilding only that frame's band-limited tables.
    pub fn replace_frame(&mut self, index: usize, samples: &[f32]) -> Result<(), Error> {
        let frame = self.frames.get_mut(index).ok_or(Error::FrameOutOfRange)?;
        *frame = Arc::new(Frame::new(samples, &Fft::new(TABLE_SIZE))?);
        Ok(())
    }

    /// Prepare a reader for a normalized frame position and the current oscillator frequency.
    /// Reuse it for a render block when frequency and position are constant.
    pub fn reader(&self, position: f64, frequency: f64, sample_rate: f64) -> Reader<'_> {
        if !position.is_finite()
            || !frequency.is_finite()
            || !sample_rate.is_finite()
            || sample_rate <= 0.0
            || frequency.abs() >= sample_rate * 0.5
        {
            return Reader { tables: None };
        }
        let p = position.clamp(0.0, 1.0) * (self.frames.len() - 1) as f64;
        let a = p as usize;
        let b = (a + 1).min(self.frames.len() - 1);
        let allowed = if frequency == 0.0 {
            f64::INFINITY
        } else {
            sample_rate * 0.5 / frequency.abs()
        };
        // Crossfade towards a richer table only after its harmonics fit below Nyquist.
        let octave = allowed.log2().max(0.0);
        let hi = (octave as usize).min(LEVELS);
        let (lo, hi, mix) = if hi == 0 {
            (0, 0, 0.0)
        } else if hi >= LEVELS {
            (LEVELS - 1, LEVELS - 1, 0.0)
        } else {
            (hi - 1, hi, (octave - hi as f64) as f32)
        };
        Reader {
            tables: Some(Tables {
                a0: &self.frames[a].levels[lo],
                a1: &self.frames[a].levels[hi],
                b0: &self.frames[b].levels[lo],
                b1: &self.frames[b].levels[hi],
                frame_mix: (p - a as f64) as f32,
                level_mix: mix,
            }),
        }
    }
}

struct Tables<'a> {
    a0: &'a [f32],
    a1: &'a [f32],
    b0: &'a [f32],
    b1: &'a [f32],
    frame_mix: f32,
    level_mix: f32,
}

/// Allocation-free interpolating reader for a prepared bank.
pub struct Reader<'a> {
    tables: Option<Tables<'a>>,
}

impl Reader<'_> {
    /// Read one sample at phase in cycles. Negative phases wrap correctly.
    pub fn sample(&self, phase: f64) -> f32 {
        let Some(t) = &self.tables else { return 0.0 };
        if !phase.is_finite() {
            return 0.0;
        }
        let x = phase.rem_euclid(1.0) * TABLE_SIZE as f64;
        let i = (x as usize).min(TABLE_SIZE - 1);
        let j = (i + 1) % TABLE_SIZE;
        let f = (x - i as f64) as f32;
        let lerp = |a: f32, b: f32, k: f32| a + (b - a) * k;
        let at = |s: &[f32]| lerp(s[i], s[j], f);
        let a = lerp(at(t.a0), at(t.a1), t.level_mix);
        let b = lerp(at(t.b0), at(t.b1), t.level_mix);
        lerp(a, b, t.frame_mix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn sine(harmonic: usize) -> Vec<f32> {
        (0..TABLE_SIZE)
            .map(|i| (TAU * harmonic as f64 * i as f64 / TABLE_SIZE as f64).sin() as f32)
            .collect()
    }

    #[test]
    fn editing_a_clone_shares_unchanged_frames_and_keeps_the_original() {
        let a = sine(1);
        let b = sine(2);
        let original = Wavetable::from_frames(&[&a, &b]).unwrap();
        let mut edited = original.clone();
        assert!(Arc::ptr_eq(&original.frames[0], &edited.frames[0]));
        assert!(Arc::ptr_eq(&original.frames[1], &edited.frames[1]));
        edited.replace_frame(1, &a).unwrap();
        assert!(Arc::ptr_eq(&original.frames[0], &edited.frames[0]));
        assert!(!Arc::ptr_eq(&original.frames[1], &edited.frames[1]));
        assert_eq!(original.frame(1).unwrap(), b);
        assert_eq!(edited.frame(1).unwrap(), a);
    }

    #[test]
    fn frame_and_phase_interpolation_preserve_levels() {
        let a = sine(1);
        let b: Vec<_> = a.iter().map(|x| x * 0.25).collect();
        let bank = Wavetable::from_frames(&[&a, &b]).unwrap();
        let reader = bank.reader(0.5, 440.0, 48000.0);
        assert!((reader.sample(0.25) - 0.625).abs() < 1e-5);
        assert!((reader.sample(1.25) - reader.sample(-0.75)).abs() < 1e-5);
        assert!(reader.sample(f64::NAN).is_finite());
    }

    #[test]
    fn extreme_finite_samples_are_rejected_before_the_fft() {
        for value in [f32::MAX, -f32::MAX, MAX_SOURCE_AMPLITUDE + 0.01] {
            assert!(matches!(
                Wavetable::from_frames(&[&[value, 0.0]]),
                Err(Error::SampleOutOfRange)
            ));
        }
        let bank =
            Wavetable::from_frames(&[&[0.0, MAX_SOURCE_AMPLITUDE, 0.0, -MAX_SOURCE_AMPLITUDE]])
                .unwrap();
        let reader = bank.reader(0.0, 440.0, 48000.0);
        assert!((0..TABLE_SIZE).all(|i| reader.sample(i as f64 / TABLE_SIZE as f64).is_finite()));
    }

    #[test]
    fn high_notes_remove_harmonics_above_nyquist() {
        let harmonic = sine(100);
        let bank = Wavetable::from_frames(&[&harmonic]).unwrap();
        let low = bank.reader(0.0, 20.0, 48000.0);
        let high = bank.reader(0.0, 2000.0, 48000.0);
        let rms = |r: &Reader<'_>| {
            ((0..TABLE_SIZE)
                .map(|i| f64::from(r.sample(i as f64 / TABLE_SIZE as f64)).powi(2))
                .sum::<f64>()
                / TABLE_SIZE as f64)
                .sqrt()
        };
        assert!(rms(&low) > 0.7);
        assert!(rms(&high) < 1e-5);
        assert_eq!(bank.reader(0.0, 24000.0, 48000.0).sample(0.25), 0.0);
    }

    #[test]
    fn importing_long_periods_rejects_frequencies_above_new_nyquist() {
        let n = 2048;
        let sine = |harmonic: usize| -> Vec<f32> {
            (0..n)
                .map(|i| (TAU * harmonic as f64 * i as f64 / n as f64).sin() as f32)
                .collect()
        };
        let bank = Wavetable::from_frames(&[&sine(50), &sine(700)]).unwrap();
        let rms = |position| {
            let reader = bank.reader(position, 20.0, 48000.0);
            ((0..TABLE_SIZE)
                .map(|i| f64::from(reader.sample(i as f64 / TABLE_SIZE as f64)).powi(2))
                .sum::<f64>()
                / TABLE_SIZE as f64)
                .sqrt()
        };
        assert!(rms(0.0) > 0.69, "passband attenuated");
        assert!(
            rms(1.0) < 1e-4,
            "out-of-band input aliased to 324 cycles: {}",
            rms(1.0)
        );
    }

    #[test]
    fn importing_and_editing_validate_before_replacing() {
        let a = sine(1);
        let mut bank =
            Wavetable::from_samples(&[a.clone(), a.clone()].concat(), TABLE_SIZE).unwrap();
        assert_eq!(bank.len(), 2);
        assert_eq!(
            bank.replace_frame(1, &[0.0, f32::NAN]),
            Err(Error::NonFiniteSample)
        );
        assert_eq!(bank.frame(1).unwrap().len(), TABLE_SIZE);
        bank.replace_frame(1, &[0.0, 0.0]).unwrap();
        assert_eq!(bank.reader(1.0, 440.0, 48000.0).sample(0.25), 0.0);
        assert!(Wavetable::from_samples(&a, 3).is_err());
        assert_eq!(bank.replace_frame(2, &a), Err(Error::FrameOutOfRange));
    }
}
