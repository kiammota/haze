// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Bounded, voice-local granular playback of immutable sample zones.
//! Grain scheduling, interpolation and windowing require no locks or allocation.

use super::sample::SampleBank;

const MAX_GRAINS: usize = 24;
const MAX_PITCH_SEMITONES: f64 = 192.0;

/// Granular scan controls. Position and jitter are independent of grain pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GranularSettings {
    /// Normalized position in the sample or its loop region.
    pub position: f32,
    pub size_seconds: f32,
    /// New grains per second.
    pub density_hz: f32,
    pub jitter: f32,
    pub spread: f32,
    /// Scan speed relative to the source sample rate. Negative values scan backwards.
    pub speed: f32,
    /// Wrap grains and the scan position at the zone's loop boundaries.
    pub looping: bool,
}

impl Default for GranularSettings {
    fn default() -> Self {
        Self {
            position: 0.0,
            size_seconds: 0.05,
            density_hz: 20.0,
            jitter: 0.0,
            spread: 0.0,
            speed: 1.0,
            looping: false,
        }
    }
}

fn bounded(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

/// A Hann-windowed grain. The oscillator recurrence avoids trigonometry per frame.
#[derive(Clone, Copy, Debug, Default)]
struct Grain {
    position: f64,
    cosine: f64,
    sine: f64,
    step_cosine: f64,
    step_sine: f64,
    remaining: u32,
    pan: [f32; 2],
}

impl Grain {
    fn new(position: f64, duration: u32, pan: f32) -> Self {
        let angle = std::f64::consts::TAU / f64::from(duration);
        let (step_sine, step_cosine) = angle.sin_cos();
        Self {
            position,
            cosine: 1.0,
            sine: 0.0,
            step_cosine,
            step_sine,
            remaining: duration,
            pan: [(1.0 - pan).sqrt(), (1.0 + pan).sqrt()],
        }
    }

    fn window(&mut self) -> f32 {
        let gain = (0.5 - 0.5 * self.cosine).clamp(0.0, 1.0) as f32;
        let cosine = self.cosine * self.step_cosine - self.sine * self.step_sine;
        self.sine = self.sine * self.step_cosine + self.cosine * self.step_sine;
        self.cosine = cosine;
        self.remaining -= 1;
        gain
    }
}

/// Each voice owns a fixed grain pool. The selected zone is looked up by index
/// during rendering; mapping searches happen only when a note starts.
#[derive(Clone, Copy, Debug)]
pub struct GranularVoice {
    grains: [Grain; MAX_GRAINS],
    zone_index: usize,
    output_rate: f64,
    key_pitch: f64,
    scan_frames: f64,
    until_spawn: f64,
    random: u32,
    last_pitch: f64,
    pitch_ratio: f64,
    active: bool,
}

impl Default for GranularVoice {
    fn default() -> Self {
        Self {
            grains: [Grain::default(); MAX_GRAINS],
            zone_index: 0,
            output_rate: 0.0,
            key_pitch: 1.0,
            scan_frames: 0.0,
            until_spawn: 0.0,
            random: 1,
            last_pitch: 0.0,
            pitch_ratio: 1.0,
            active: false,
        }
    }
}

impl GranularVoice {
    /// Select the matching zone and prepare its pitch outside the render loop.
    pub fn start(bank: &SampleBank, key: u8, velocity: f32, output_rate: f64) -> Option<Self> {
        if !output_rate.is_finite() || !(1.0..=768_000.0).contains(&output_rate) || key > 127 {
            return None;
        }
        let zone_index = bank.zone_index(key, velocity)?;
        let zone = bank.zone_at(zone_index)?;
        let semitones = f64::from(key) - f64::from(zone.spec().root_key);
        Some(Self {
            zone_index,
            output_rate,
            key_pitch: 2.0_f64.powf(semitones / 12.0),
            random: (u32::from(key) << 16) ^ velocity.to_bits() ^ 0xa511_e9b3,
            active: true,
            ..Self::default()
        })
    }

    /// Change the output rate without restarting grains or changing their
    /// duration in seconds. Call this when the host changes its sample rate.
    pub fn set_output_rate(&mut self, output_rate: f64) {
        if !output_rate.is_finite()
            || !(1.0..=768_000.0).contains(&output_rate)
            || self.output_rate == output_rate
        {
            return;
        }
        if self.output_rate > 0.0 {
            let ratio = output_rate / self.output_rate;
            self.until_spawn *= ratio;
            for grain in self.grains.iter_mut().filter(|grain| grain.remaining > 0) {
                grain.remaining = (f64::from(grain.remaining) * ratio)
                    .round()
                    .clamp(1.0, u32::MAX as f64) as u32;
                let angle = grain.step_sine.atan2(grain.step_cosine) / ratio;
                (grain.step_sine, grain.step_cosine) = angle.sin_cos();
            }
        }
        self.output_rate = output_rate;
    }

    /// Render using a semitone offset relative to the played key.
    pub fn next(
        &mut self,
        bank: &SampleBank,
        pitch_semitones: f64,
        settings: GranularSettings,
    ) -> [f32; 2] {
        let pitch = if pitch_semitones.is_finite() {
            pitch_semitones.clamp(-MAX_PITCH_SEMITONES, MAX_PITCH_SEMITONES)
        } else {
            0.0
        };
        if pitch != self.last_pitch {
            self.pitch_ratio = 2.0_f64.powf(pitch / 12.0);
            self.last_pitch = pitch;
        }
        self.render(bank, self.pitch_ratio, settings)
    }

    /// Render with a prepared pitch ratio relative to the played key.
    pub fn next_ratio(
        &mut self,
        bank: &SampleBank,
        pitch_ratio: f64,
        settings: GranularSettings,
    ) -> [f32; 2] {
        let ratio = if pitch_ratio.is_finite() {
            pitch_ratio.clamp(1.0 / 65_536.0, 65_536.0)
        } else {
            1.0
        };
        // The next semitone call must recalculate even if its offset is zero.
        self.last_pitch = f64::NAN;
        self.render(bank, ratio, settings)
    }

    fn random_bipolar(&mut self) -> f32 {
        // Xorshift32. A nonzero seed is required for the sequence to advance.
        let mut x = self.random;
        if x == 0 {
            x = 1;
        }
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random = x;
        (x as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32
    }

    fn render(
        &mut self,
        bank: &SampleBank,
        pitch_ratio: f64,
        settings: GranularSettings,
    ) -> [f32; 2] {
        if !self.active {
            return [0.0; 2];
        }
        let Some(zone) = bank.zone_at(self.zone_index) else {
            self.active = false;
            return [0.0; 2];
        };
        let frames = zone.frame_count();
        let source_step = zone.sample_rate() / self.output_rate;
        let loop_range = if settings.looping {
            zone.spec().loop_range.clone().unwrap_or(0..frames)
        } else {
            0..frames
        };
        let range_start = loop_range.start as f64;
        let range_end = loop_range.end as f64;
        let range_length = range_end - range_start;
        let size = f64::from(bounded(settings.size_seconds, 0.01, 0.2, 0.05));
        let density = f64::from(bounded(settings.density_hz, 1.0, 100.0, 20.0));
        let interval = (self.output_rate / density).max(1.0);
        self.until_spawn = self.until_spawn.min(interval);

        if self.until_spawn <= 0.0 {
            self.until_spawn += interval;
            let position = range_start
                + f64::from(bounded(settings.position, 0.0, 1.0, 0.0))
                    * (range_length - 1.0).max(0.0)
                + self.scan_frames;
            let jitter = f64::from(bounded(settings.jitter, 0.0, 1.0, 0.0))
                * size
                * zone.sample_rate()
                * 2.0;
            let offset = f64::from(self.random_bipolar()) * jitter;
            let pan = self.random_bipolar() * bounded(settings.spread, 0.0, 1.0, 0.0);
            let position = if settings.looping {
                range_start + (position + offset - range_start).rem_euclid(range_length)
            } else {
                position + offset
            };
            // If automation temporarily exceeds the pool, keep existing
            // grains intact and omit the new grain.
            if (range_start..range_end).contains(&position)
                && let Some(grain) = self.grains.iter_mut().find(|grain| grain.remaining == 0)
            {
                let duration = (size * self.output_rate)
                    .round()
                    .clamp(2.0, u32::MAX as f64) as u32;
                *grain = Grain::new(position, duration, pan);
            }
        }
        self.until_spawn -= 1.0;

        let mut output = [0.0; 2];
        let step = source_step * self.key_pitch * pitch_ratio;
        let normalization = (2.0 / (density * size)).min(1.0) as f32;
        for grain in &mut self.grains {
            if grain.remaining == 0 {
                continue;
            }
            if settings.looping && (grain.position < range_start || grain.position >= range_end) {
                grain.position =
                    range_start + (grain.position - range_start).rem_euclid(range_length);
            }
            if !(range_start..range_end).contains(&grain.position) {
                grain.remaining = 0;
                continue;
            }
            let frame = zone.interpolated_frame(grain.position, settings.looping);
            let mut gain = grain.window() * normalization;
            if !settings.looping {
                // Fade a grain that reaches the edge of the sample, even when
                // the grain's window itself has not yet reached its end.
                let edge_frames = (zone.sample_rate() * 0.001).max(1.0);
                let edge = (grain.position - range_start).min(range_end - grain.position);
                gain *= (edge / edge_frames).clamp(0.0, 1.0) as f32;
            }
            output[0] += frame[0] * grain.pan[0] * gain;
            output[1] += frame[1] * grain.pan[1] * gain;
            grain.position += step;
        }
        self.scan_frames += f64::from(bounded(settings.speed, -2.0, 2.0, 1.0)) * source_step;
        // Avoid unbounded growth during very long looping sessions.
        if settings.looping && self.scan_frames.abs() > range_length * 1024.0 {
            self.scan_frames = self.scan_frames.rem_euclid(range_length);
        }
        output
    }
}

#[cfg(test)]
#[path = "granular_tests.rs"]
mod tests;
