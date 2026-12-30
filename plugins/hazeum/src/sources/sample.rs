// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Immutable sample zones and a voice-local, allocation-free sample player.
//! Decode and validate banks on a worker or UI thread before publishing them.

use std::ops::Range;
use std::mem::size_of;
use std::sync::Arc;

mod codec;
pub mod slicing;
mod wav;

#[cfg(test)]
mod tests;

/// Bounds the encoded bank and the amount of decoded PCM retained by it.
pub const MAX_BANK_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ZONES: usize = 128;
const MAX_AMPLITUDE: f32 = 16.0;
const MAX_SAMPLE_RATE: f64 = 384_000.0;
const MAX_PITCH_OFFSET: f64 = 192.0;

/// MIDI key and normalized velocity ranges are inclusive. The loop uses
/// half-open frame indices, regardless of the number of audio channels.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleZoneSpec {
    pub key_low: u8,
    pub key_high: u8,
    pub velocity_low: f32,
    pub velocity_high: f32,
    pub root_key: u8,
    pub sample_rate: f64,
    pub channels: u8,
    pub loop_range: Option<Range<usize>>,
}

impl Default for SampleZoneSpec {
    fn default() -> Self {
        Self {
            key_low: 0,
            key_high: 127,
            velocity_low: 0.0,
            velocity_high: 1.0,
            root_key: 60,
            sample_rate: 44_100.0,
            channels: 1,
            loop_range: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleError {
    InvalidZone,
    InvalidPcm,
    InvalidFormat,
    UnsupportedFormat,
    TooLarge,
}

impl std::fmt::Display for SampleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidZone => "Invalid sample zone or loop range",
            Self::InvalidPcm => "Sample contains invalid PCM data",
            Self::InvalidFormat => "Invalid or truncated sample data",
            Self::UnsupportedFormat => "Unsupported sample format",
            Self::TooLarge => "Sample bank exceeds the size limit",
        })
    }
}

impl std::error::Error for SampleError {}

/// PCM is interleaved and shared by snapshots. Construction checks all data.
#[derive(Clone, Debug)]
pub struct SampleZone {
    spec: SampleZoneSpec,
    pcm: Arc<[f32]>,
    pcm_hash: u64,
}

impl SampleZone {
    pub fn new(spec: SampleZoneSpec, interleaved: Vec<f32>) -> Result<Self, SampleError> {
        if !valid_spec(&spec)
            || interleaved.is_empty()
            || !interleaved.len().is_multiple_of(usize::from(spec.channels))
        {
            return Err(SampleError::InvalidZone);
        }
        if interleaved.len()
            > (MAX_BANK_BYTES - codec::HEADER_BYTES - codec::ZONE_BYTES) / size_of::<f32>()
        {
            return Err(SampleError::TooLarge);
        }
        let frames = interleaved.len() / usize::from(spec.channels);
        if spec
            .loop_range
            .as_ref()
            .is_some_and(|r| r.start >= r.end || r.end > frames || r.end - r.start < 2)
        {
            return Err(SampleError::InvalidZone);
        }
        if interleaved
            .iter()
            .any(|v| !v.is_finite() || v.abs() > MAX_AMPLITUDE)
        {
            return Err(SampleError::InvalidPcm);
        }
        let pcm_hash = pcm_hash(&interleaved);
        Ok(Self {
            spec,
            pcm: interleaved.into(),
            pcm_hash,
        })
    }

    /// Import a mono or stereo RIFF/WAVE file. The file's rate and channel
    /// count replace those in the supplied zone mapping.
    pub fn from_wav(bytes: &[u8], spec: SampleZoneSpec) -> Result<Self, SampleError> {
        wav::decode(bytes, spec)
    }

    pub fn spec(&self) -> &SampleZoneSpec {
        &self.spec
    }

    /// Change the keyboard mapping while sharing the immutable PCM.
    pub fn with_mapping(
        &self,
        key_low: u8,
        key_high: u8,
        root_key: u8,
    ) -> Result<Self, SampleError> {
        let mut spec = self.spec.clone();
        spec.key_low = key_low;
        spec.key_high = key_high;
        spec.root_key = root_key;
        if !valid_spec(&spec) {
            return Err(SampleError::InvalidZone);
        }
        Ok(Self {
            spec,
            pcm: self.pcm.clone(),
            pcm_hash: self.pcm_hash,
        })
    }

    /// Content fingerprint, cached when the PCM is decoded.
    pub fn pcm_hash(&self) -> u64 {
        self.pcm_hash
    }

    pub fn frame_count(&self) -> usize {
        self.pcm.len() / usize::from(self.spec.channels)
    }

    pub fn sample_rate(&self) -> f64 {
        self.spec.sample_rate
    }

    /// Read a stereo frame, duplicating mono. Out-of-range frames are silent.
    pub fn frame(&self, index: usize) -> [f32; 2] {
        let channels = usize::from(self.spec.channels);
        let Some(offset) = index.checked_mul(channels) else {
            return [0.0; 2];
        };
        let Some(&left) = self.pcm.get(offset) else {
            return [0.0; 2];
        };
        let right = if channels == 2 {
            self.pcm[offset + 1]
        } else {
            left
        };
        [left, right]
    }

    /// Four-point Catmull-Rom cubic interpolation with smooth loop-boundary
    /// crossfading for musical multisamples. Frames before the loop remain
    /// available as pre-roll, and short synthetic test buffers retain exact endpoints.
    pub fn interpolated_frame(&self, position: f64, looping: bool) -> [f32; 2] {
        if !position.is_finite() || position < 0.0 {
            return [0.0; 2];
        }
        let frames = self.frame_count();
        if frames == 0 {
            return [0.0; 2];
        }
        let loop_range = self.playback_loop(looping);
        let wrapped = match &loop_range {
            Some(range) if position >= range.end as f64 => {
                range.start as f64
                    + (position - range.start as f64).rem_euclid((range.end - range.start) as f64)
            }
            _ => position,
        };
        if wrapped >= frames as f64 {
            return [0.0; 2];
        }
        let sample_at = |pos: f64| -> [f32; 2] {
            let idx = pos as usize;
            let t = (pos - idx as f64) as f32;
            let next_idx = if let Some(ref range) = loop_range {
                if idx + 1 >= range.end && idx >= range.start {
                    range.start
                } else {
                    (idx + 1).min(frames.saturating_sub(1))
                }
            } else {
                (idx + 1).min(frames.saturating_sub(1))
            };
            if frames < 16 {
                let a = self.frame(idx);
                let b = self.frame(next_idx);
                return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            }
            let step_opt = |delta: isize| -> Option<usize> {
                if let Some(ref range) = loop_range {
                    let len = (range.end - range.start) as isize;
                    if idx >= range.start && idx < range.end && len > 0 {
                        let rel = (idx - range.start) as isize + delta;
                        return Some(range.start + rel.rem_euclid(len) as usize);
                    }
                }
                let target = idx as isize + delta;
                if target >= 0 && (target as usize) < frames {
                    Some(target as usize)
                } else {
                    None
                }
            };
            let p1 = self.frame(idx);
            let p2 = self.frame(next_idx);
            let p0 = step_opt(-1)
                .map(|i| self.frame(i))
                .unwrap_or([2.0 * p1[0] - p2[0], 2.0 * p1[1] - p2[1]]);
            let p3 = step_opt(2)
                .map(|i| self.frame(i))
                .unwrap_or([2.0 * p2[0] - p1[0], 2.0 * p2[1] - p1[1]]);
            let t2 = t * t;
            let t3 = t2 * t;
            std::array::from_fn(|ch| {
                0.5 * ((2.0 * p1[ch])
                    + (-p0[ch] + p2[ch]) * t
                    + (2.0 * p0[ch] - 5.0 * p1[ch] + 4.0 * p2[ch] - p3[ch]) * t2
                    + (-p0[ch] + 3.0 * p1[ch] - 3.0 * p2[ch] + p3[ch]) * t3)
            })
        };

        let out = sample_at(wrapped);
        // Smoothly crossfade the final 64 frames of long loops with pre-loop frames
        // when pre-roll exists, eliminating boundary clicks on sustained instruments.
        if let Some(ref range) = loop_range {
            const LOOP_XFADE: usize = 64;
            let loop_len = range.end.saturating_sub(range.start);
            if loop_len >= LOOP_XFADE * 4 && range.start >= LOOP_XFADE {
                let xfade_start = (range.end - LOOP_XFADE) as f64;
                if wrapped >= xfade_start && wrapped < range.end as f64 {
                    let alpha =
                        ((wrapped - xfade_start) / LOOP_XFADE as f64).clamp(0.0, 1.0) as f32;
                    let pre_pos = (range.start - LOOP_XFADE) as f64 + (wrapped - xfade_start);
                    let pre = sample_at(pre_pos);
                    return std::array::from_fn(|ch| out[ch] * (1.0 - alpha) + pre[ch] * alpha);
                }
            }
        }
        out
    }

    fn playback_loop(&self, looping: bool) -> Option<Range<usize>> {
        if looping {
            Some(
                self.spec
                    .loop_range
                    .clone()
                    .unwrap_or(0..self.frame_count()),
            )
        } else {
            None
        }
    }
}

fn pcm_hash(samples: &[f32]) -> u64 {
    let mut hash = blake3::Hasher::new();
    let mut bytes = [0u8; 4096];
    for chunk in samples.chunks(bytes.len() / 4) {
        for (value, dst) in chunk.iter().zip(bytes.as_chunks_mut::<4>().0.iter_mut()) {
            dst.copy_from_slice(&value.to_bits().to_le_bytes());
        }
        hash.update(&bytes[..chunk.len() * 4]);
    }
    u64::from_le_bytes(
        hash.finalize().as_bytes()[..8]
            .try_into()
            .expect("eight hash bytes"),
    )
}

fn valid_spec(spec: &SampleZoneSpec) -> bool {
    spec.key_low <= spec.key_high
        && spec.key_high <= 127
        && spec.root_key <= 127
        && spec.velocity_low.is_finite()
        && spec.velocity_high.is_finite()
        && 0.0 <= spec.velocity_low
        && spec.velocity_low <= spec.velocity_high
        && spec.velocity_high <= 1.0
        && spec.sample_rate.is_finite()
        && (1.0..=MAX_SAMPLE_RATE).contains(&spec.sample_rate)
        && matches!(spec.channels, 1 | 2)
}

/// A validated collection of zones. If ranges overlap, the first match wins.
#[derive(Clone, Debug, Default)]
pub struct SampleBank {
    zones: Vec<SampleZone>,
}

impl SampleBank {
    pub fn new(zones: Vec<SampleZone>) -> Result<Self, SampleError> {
        if zones.len() > MAX_ZONES {
            return Err(SampleError::TooLarge);
        }
        let bank = Self { zones };
        codec::encoded_size(&bank)?;
        Ok(bank)
    }

    pub fn zones(&self) -> &[SampleZone] {
        &self.zones
    }

    pub fn zone(&self, key: u8, velocity: f32) -> Option<&SampleZone> {
        self.zone_index(key, velocity)
            .and_then(|index| self.zones.get(index))
    }

    pub fn zone_index(&self, key: u8, velocity: f32) -> Option<usize> {
        if !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) {
            return None;
        }
        self.zones.iter().position(|zone| {
            let spec = &zone.spec;
            (spec.key_low..=spec.key_high).contains(&key)
                && (spec.velocity_low..=spec.velocity_high).contains(&velocity)
        })
    }

    /// Read a previously selected zone without searching the mapping again.
    pub fn zone_at(&self, index: usize) -> Option<&SampleZone> {
        self.zones.get(index)
    }

    /// HZSM v1 stores zone mapping, loop metadata and interleaved float PCM.
    pub fn encode(&self) -> Result<Vec<u8>, SampleError> {
        codec::encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, SampleError> {
        codec::decode(bytes)
    }
}

/// Voice-local cursor. A bank may be shared by any number of voices.
#[derive(Clone, Copy, Debug, Default)]
pub struct SampleVoice {
    zone_index: usize,
    position: f64,
    output_rate: f64,
    base_step: f64,
    last_pitch: f64,
    step: f64,
    active: bool,
}

impl SampleVoice {
    pub fn start(bank: &SampleBank, key: u8, velocity: f32, output_rate: f64) -> Option<Self> {
        let index = bank.zone_index(key, velocity)?;
        Self::start_zone(bank, index, key, output_rate)
    }

    /// Sample mode always uses the first zone, regardless of its mapping.
    pub fn start_first(
        bank: &SampleBank,
        key: u8,
        velocity: f32,
        output_rate: f64,
    ) -> Option<Self> {
        if !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) {
            return None;
        }
        Self::start_zone(bank, 0, key, output_rate)
    }

    /// Start an already selected zone. The played key is still used for pitch.
    pub fn start_zone(
        bank: &SampleBank,
        zone_index: usize,
        key: u8,
        output_rate: f64,
    ) -> Option<Self> {
        if key > 127 {
            return None;
        }
        if !output_rate.is_finite() || !(1.0..=768_000.0).contains(&output_rate) {
            return None;
        }
        let zone = bank.zone_at(zone_index)?;
        let semitones = f64::from(key) - f64::from(zone.spec.root_key);
        let base_step = zone.sample_rate() / output_rate * 2.0_f64.powf(semitones / 12.0);
        Some(Self {
            zone_index,
            position: 0.0,
            output_rate,
            base_step,
            last_pitch: 0.0,
            step: base_step,
            active: true,
        })
    }

    /// Set the initial cursor from a normalized position. Call when starting a
    /// voice to avoid discontinuities during playback.
    pub fn set_position(&mut self, bank: &SampleBank, normalized: f32) {
        let Some(zone) = bank.zone_at(self.zone_index) else {
            return;
        };
        let position = if normalized.is_finite() {
            normalized.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.position = f64::from(position) * zone.frame_count().saturating_sub(1) as f64;
    }

    /// Change the output rate without moving the current cursor.
    pub fn set_output_rate(&mut self, output_rate: f64) -> bool {
        if !self.active || !output_rate.is_finite() || !(1.0..=768_000.0).contains(&output_rate) {
            return false;
        }
        let scale = self.output_rate / output_rate;
        self.base_step *= scale;
        self.step *= scale;
        self.output_rate = output_rate;
        true
    }

    /// Read one stereo frame. Pitch is a semitone offset from the played key.
    /// Recompute the pitch multiplier only when modulation changes it.
    pub fn next(&mut self, bank: &SampleBank, pitch_semitones: f64, looping: bool) -> [f32; 2] {
        if !self.active {
            return [0.0; 2];
        }
        let pitch = if pitch_semitones.is_finite() {
            pitch_semitones.clamp(-MAX_PITCH_OFFSET, MAX_PITCH_OFFSET)
        } else {
            0.0
        };
        if pitch != self.last_pitch {
            self.step = self.base_step * 2.0_f64.powf(pitch / 12.0);
            self.last_pitch = pitch;
        }
        self.read(bank, looping)
    }

    /// Render with a prepared frequency ratio relative to the played key.
    /// This avoids exponentiation in the callback when pitch is constant over a block.
    pub fn next_ratio(&mut self, bank: &SampleBank, pitch_ratio: f64, looping: bool) -> [f32; 2] {
        if !self.active {
            return [0.0; 2];
        }
        let ratio = if pitch_ratio.is_finite() {
            pitch_ratio.clamp(1.0 / 65_536.0, 65_536.0)
        } else {
            1.0
        };
        self.step = self.base_step * ratio;
        // Force the semitone path to recalculate if the caller switches back.
        self.last_pitch = f64::NAN;
        self.read(bank, looping)
    }

    fn read(&mut self, bank: &SampleBank, looping: bool) -> [f32; 2] {
        let Some(zone) = bank.zone_at(self.zone_index) else {
            self.active = false;
            return [0.0; 2];
        };
        if let Some(range) = zone.playback_loop(looping) {
            if self.position >= range.end as f64 {
                self.position = range.start as f64
                    + (self.position - range.start as f64)
                        .rem_euclid((range.end - range.start) as f64);
            }
        } else if self.position >= zone.frame_count() as f64 {
            self.active = false;
            return [0.0; 2];
        }
        let frame = zone.interpolated_frame(self.position, looping);
        self.position += self.step;
        frame
    }

    pub fn active(&self) -> bool {
        self.active
    }
}
