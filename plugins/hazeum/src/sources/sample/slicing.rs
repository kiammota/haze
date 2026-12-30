// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Offline transient analysis and sample slicing. Run these operations on a
//! worker before publishing a new immutable bank to the audio thread.

use std::ops::Range;

use super::{SampleBank, SampleError, SampleZone, MAX_ZONES};

const ANALYSIS_WINDOW_SECONDS: f64 = 0.005;
const MIN_SLICE_SECONDS: f64 = 0.010;
const ZERO_SEARCH_SECONDS: f64 = 0.002;
const PREVIEW_BINS: usize = 1024;

/// Sorted slice starts in source frames. Frame zero always starts the first
/// slice. The end of the final slice is the end of the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SliceMarkers {
    starts: Vec<usize>,
    frames: usize,
    limit: usize,
}

impl SliceMarkers {
    pub fn new(frames: usize, limit: usize) -> Result<Self, SampleError> {
        if frames < 2 || limit == 0 {
            return Err(SampleError::InvalidZone);
        }
        Ok(Self {
            starts: vec![0],
            frames,
            limit: limit.min(MAX_ZONES),
        })
    }

    pub fn starts(&self) -> &[usize] {
        &self.starts
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn range(&self, index: usize) -> Option<Range<usize>> {
        let start = *self.starts.get(index)?;
        let end = self.starts.get(index + 1).copied().unwrap_or(self.frames);
        Some(start..end)
    }

    /// Insert a boundary without creating an empty or one-frame slice.
    pub fn insert(&mut self, frame: usize) -> Option<usize> {
        if self.starts.len() >= self.limit || frame < 2 || frame > self.frames.saturating_sub(2) {
            return None;
        }
        let index = self.starts.partition_point(|&start| start < frame);
        if index == 0
            || frame - self.starts[index - 1] < 2
            || self.starts.get(index).is_some_and(|&next| next - frame < 2)
        {
            return None;
        }
        self.starts.insert(index, frame);
        Some(index)
    }

    /// The first boundary is fixed at the start of the source.
    pub fn move_start(&mut self, index: usize, frame: usize) -> bool {
        if index == 0 || index >= self.starts.len() {
            return false;
        }
        let low = self.starts[index - 1].saturating_add(2);
        let high = self
            .starts
            .get(index + 1)
            .copied()
            .unwrap_or(self.frames)
            .saturating_sub(2);
        if low > high {
            return false;
        }
        let frame = frame.clamp(low, high);
        let changed = self.starts[index] != frame;
        self.starts[index] = frame;
        changed
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index == 0 || index >= self.starts.len() {
            return false;
        }
        self.starts.remove(index);
        true
    }
}

/// A compact waveform preview computed off the UI and audio threads.
#[derive(Clone, Debug)]
pub struct SlicePreview {
    pub markers: SliceMarkers,
    /// Minimum and maximum across both channels for each display bin.
    pub peaks: Vec<[f32; 2]>,
    pub sample_rate: f64,
}

/// Detect amplitude onsets using windowed RMS growth. Sensitivity ranges from
/// 0 (fewer markers) to 1 (more markers). The strongest candidates are kept
/// when the keyboard or bank has a limited number of available zones.
pub fn analyze(
    zone: &SampleZone,
    sensitivity: f32,
    limit: usize,
) -> Result<SlicePreview, SampleError> {
    let frames = zone.frame_count();
    let mut markers = SliceMarkers::new(frames, limit)?;
    let rate = zone.sample_rate();
    let window = (rate * ANALYSIS_WINDOW_SECONDS).round().max(1.0) as usize;
    let spacing = (rate * MIN_SLICE_SECONDS).round().max(2.0) as usize;
    let search = (rate * ZERO_SEARCH_SECONDS).round() as usize;
    let mut energies = Vec::with_capacity(frames.div_ceil(window));
    for start in (0..frames).step_by(window) {
        let end = start.saturating_add(window).min(frames);
        let energy: f64 = (start..end)
            .map(|frame| {
                let [left, right] = zone.frame(frame);
                (f64::from(left).powi(2) + f64::from(right).powi(2)) * 0.5
            })
            .sum();
        energies.push((energy / (end - start) as f64).sqrt() as f32);
    }
    let strengths: Vec<f32> = energies
        .iter()
        .enumerate()
        .map(|(index, &energy)| {
            let previous = index.checked_sub(1).map_or(0.0, |i| energies[i]);
            (energy - previous * 1.15).max(0.0)
        })
        .collect();
    let sensitivity = if sensitivity.is_finite() {
        sensitivity.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let peak = strengths.iter().copied().fold(0.0_f32, f32::max);
    // An absolute floor prevents numerical noise from becoming a slice.
    let threshold = (peak * (0.50 - 0.45 * sensitivity)).max(0.000_01);
    let mut candidates: Vec<_> = strengths
        .iter()
        .enumerate()
        .filter(|(i, strength)| {
            **strength >= threshold
                && (*i == 0 || **strength > strengths[*i - 1])
                && (*i + 1 == strengths.len() || **strength >= strengths[*i + 1])
        })
        .map(|(i, &strength)| (i.saturating_mul(window), strength))
        .collect();
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (frame, _) in candidates {
        if markers.starts.len() >= markers.limit {
            break;
        }
        if frame < spacing || frames - frame < 2 {
            continue;
        }
        if markers
            .starts
            .iter()
            .any(|&start| start.abs_diff(frame) < spacing)
        {
            continue;
        }
        // Search only backwards, so a sharp attack is never discarded.
        let boundary = nearest_quiet_frame(zone, frame, search);
        if markers
            .starts
            .iter()
            .all(|&start| start.abs_diff(boundary) >= spacing)
        {
            markers.insert(boundary);
        }
    }
    let peaks = waveform_peaks(zone);
    Ok(SlicePreview {
        markers,
        peaks,
        sample_rate: rate,
    })
}

fn nearest_quiet_frame(zone: &SampleZone, frame: usize, search: usize) -> usize {
    (frame.saturating_sub(search)..=frame)
        .min_by(|&a, &b| {
            let amplitude = |index| {
                let [left, right] = zone.frame(index);
                left.abs().max(right.abs())
            };
            amplitude(a)
                .total_cmp(&amplitude(b))
                .then_with(|| b.cmp(&a))
        })
        .unwrap_or(frame)
}

fn waveform_peaks(zone: &SampleZone) -> Vec<[f32; 2]> {
    let frames = zone.frame_count();
    let bins = frames.min(PREVIEW_BINS);
    (0..bins)
        .map(|bin| {
            let start = bin * frames / bins;
            let end = (bin + 1) * frames / bins;
            let mut bounds = [f32::INFINITY, f32::NEG_INFINITY];
            for frame in start..end {
                for value in zone.frame(frame) {
                    bounds[0] = bounds[0].min(value);
                    bounds[1] = bounds[1].max(value);
                }
            }
            bounds
        })
        .collect()
}

/// Replace one zone with slices on consecutive keys. The remaining zones and
/// PCM are preserved. The source zone's key range bounds the available keys.
/// This allocates and validates PCM and must never run in the audio callback.
pub fn slice_bank(
    bank: &SampleBank,
    zone_index: usize,
    markers: &SliceMarkers,
) -> Result<SampleBank, SampleError> {
    let zone = bank.zone_at(zone_index).ok_or(SampleError::InvalidZone)?;
    if zone.frame_count() != markers.frames || markers.starts.is_empty() {
        return Err(SampleError::InvalidZone);
    }
    let count = markers.starts.len();
    let spec = zone.spec();
    let key_count = usize::from(spec.key_high) - usize::from(spec.key_low) + 1;
    if count > key_count || bank.zones().len() - 1 + count > MAX_ZONES {
        return Err(SampleError::TooLarge);
    }
    let highest_first_key = usize::from(spec.key_high) + 1 - count;
    let first_key = usize::from(spec.root_key).clamp(usize::from(spec.key_low), highest_first_key);
    let mut zones = Vec::with_capacity(bank.zones().len() - 1 + count);
    zones.extend_from_slice(&bank.zones()[..zone_index]);
    for index in 0..count {
        let range = markers.range(index).ok_or(SampleError::InvalidZone)?;
        let key = (first_key + index) as u8;
        zones.push(zone.slice_frames(range, key)?);
    }
    zones.extend_from_slice(&bank.zones()[zone_index + 1..]);
    SampleBank::new(zones)
}

impl SampleZone {
    /// Copy a half-open frame range into an independently mapped sample.
    pub fn slice_frames(&self, range: Range<usize>, key: u8) -> Result<Self, SampleError> {
        if key > 127
            || range.end > self.frame_count()
            || range.start >= range.end
            || range.end - range.start < 2
        {
            return Err(SampleError::InvalidZone);
        }
        let mut spec = self.spec.clone();
        spec.key_low = key;
        spec.key_high = key;
        spec.root_key = key;
        spec.loop_range = spec.loop_range.and_then(|loop_range| {
            let start = loop_range.start.max(range.start);
            let end = loop_range.end.min(range.end);
            (end.saturating_sub(start) >= 2).then(|| start - range.start..end - range.start)
        });
        let channels = usize::from(spec.channels);
        let pcm = self.pcm[range.start * channels..range.end * channels].to_vec();
        Self::new(spec, pcm)
    }
}

#[cfg(test)]
mod tests;
