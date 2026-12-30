// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Decode external audio and prepare keyboard mappings outside the callback.

use std::path::Path;

use super::sample::{SampleBank, SampleZone, SampleZoneSpec, MAX_BANK_BYTES};

/// Replace a bank with one sample, or split the largest existing key range
/// to make room for a new zone. Existing PCM is shared without copying.
pub fn load(path: &Path, bank: &SampleBank, append: bool) -> Result<SampleBank, String> {
    // The shared decoder returns stereo frames. Leave space for bank metadata.
    let max_frames = (MAX_BANK_BYTES - 4096) / (2 * size_of::<f32>());
    let audio =
        engine::sample::load_bounded(path, max_frames).map_err(|error| error.to_string())?;
    if audio.left.len() != audio.right.len() || audio.left.is_empty() {
        return Err("Invalid decoded audio".into());
    }
    let mut pcm = Vec::with_capacity(audio.frames() * 2);
    for (left, right) in audio.left.into_iter().zip(audio.right) {
        pcm.extend([left, right]);
    }
    let mut zones = if append {
        bank.zones().to_vec()
    } else {
        Vec::new()
    };
    let mut spec = SampleZoneSpec {
        sample_rate: f64::from(audio.rate),
        channels: 2,
        ..Default::default()
    };
    if !zones.is_empty() {
        let Some((index, zone)) = zones.iter().enumerate().max_by_key(|(_, zone)| {
            u16::from(zone.spec().key_high) - u16::from(zone.spec().key_low)
        }) else {
            unreachable!()
        };
        let mapping = zone.spec();
        if mapping.key_low == mapping.key_high {
            return Err("No key range remains for a new zone".into());
        }
        let midpoint = ((u16::from(mapping.key_low) + u16::from(mapping.key_high)) / 2) as u8;
        let high = mapping.key_high;
        let low = mapping.key_low;
        let root = mapping.root_key.clamp(low, midpoint);
        zones[index] = zone
            .with_mapping(low, midpoint, root)
            .map_err(|error| error.to_string())?;
        spec.key_low = midpoint + 1;
        spec.key_high = high;
        spec.root_key = ((u16::from(spec.key_low) + u16::from(spec.key_high)) / 2) as u8;
    }
    zones.push(SampleZone::new(spec, pcm).map_err(|error| error.to_string())?);
    SampleBank::new(zones).map_err(|error| error.to_string())
}
