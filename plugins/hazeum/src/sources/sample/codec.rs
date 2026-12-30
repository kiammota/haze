// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! HZSM v1 stores a bounded zone map followed by little-endian float PCM.

use super::{MAX_BANK_BYTES, MAX_ZONES, SampleBank, SampleError, SampleZone, SampleZoneSpec};

const MAGIC: &[u8; 4] = b"HZSM";
const VERSION: u16 = 1;
pub(super) const HEADER_BYTES: usize = 8;
pub(super) const ZONE_BYTES: usize = 32;
const NO_LOOP: u32 = u32::MAX;

pub(super) fn encoded_size(bank: &SampleBank) -> Result<usize, SampleError> {
    let mut size = HEADER_BYTES;
    for zone in &bank.zones {
        let pcm_bytes = zone.pcm.len().checked_mul(4).ok_or(SampleError::TooLarge)?;
        size = size
            .checked_add(ZONE_BYTES)
            .and_then(|n| n.checked_add(pcm_bytes))
            .ok_or(SampleError::TooLarge)?;
        if size > MAX_BANK_BYTES {
            return Err(SampleError::TooLarge);
        }
    }
    Ok(size)
}

pub(super) fn encode(bank: &SampleBank) -> Result<Vec<u8>, SampleError> {
    let mut bytes = Vec::with_capacity(encoded_size(bank)?);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&(bank.zones.len() as u16).to_le_bytes());
    for zone in &bank.zones {
        let spec = &zone.spec;
        bytes.extend_from_slice(&[spec.key_low, spec.key_high, spec.root_key, spec.channels]);
        bytes.extend_from_slice(&spec.velocity_low.to_le_bytes());
        bytes.extend_from_slice(&spec.velocity_high.to_le_bytes());
        bytes.extend_from_slice(&spec.sample_rate.to_le_bytes());
        let (start, end) = spec
            .loop_range
            .as_ref()
            .map_or((NO_LOOP, NO_LOOP), |range| {
                // A validated bank is smaller than 64 MiB, so frame indices fit in u32.
                (range.start as u32, range.end as u32)
            });
        bytes.extend_from_slice(&start.to_le_bytes());
        bytes.extend_from_slice(&end.to_le_bytes());
        bytes.extend_from_slice(&(zone.pcm.len() as u32).to_le_bytes());
        for value in zone.pcm.iter() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    Ok(bytes)
}

struct Reader<'a> {
    remaining: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], SampleError> {
        let (value, rest) = self
            .remaining
            .split_at_checked(len)
            .ok_or(SampleError::InvalidFormat)?;
        self.remaining = rest;
        Ok(value)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], SampleError> {
        self.take(N)?
            .try_into()
            .map_err(|_| SampleError::InvalidFormat)
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<SampleBank, SampleError> {
    if bytes.len() > MAX_BANK_BYTES {
        return Err(SampleError::TooLarge);
    }
    let mut reader = Reader { remaining: bytes };
    if &reader.array::<4>()? != MAGIC {
        return Err(SampleError::InvalidFormat);
    }
    if u16::from_le_bytes(reader.array()?) != VERSION {
        return Err(SampleError::UnsupportedFormat);
    }
    let count = usize::from(u16::from_le_bytes(reader.array()?));
    if count > MAX_ZONES {
        return Err(SampleError::TooLarge);
    }
    let mut zones = Vec::with_capacity(count);
    for _ in 0..count {
        let [key_low, key_high, root_key, channels] = reader.array()?;
        let velocity_low = f32::from_le_bytes(reader.array()?);
        let velocity_high = f32::from_le_bytes(reader.array()?);
        let sample_rate = f64::from_le_bytes(reader.array()?);
        let start = u32::from_le_bytes(reader.array()?);
        let end = u32::from_le_bytes(reader.array()?);
        let loop_range = match (start, end) {
            (NO_LOOP, NO_LOOP) => None,
            (NO_LOOP, _) | (_, NO_LOOP) => return Err(SampleError::InvalidFormat),
            _ => Some(start as usize..end as usize),
        };
        let samples = u32::from_le_bytes(reader.array()?) as usize;
        let pcm_bytes = samples.checked_mul(4).ok_or(SampleError::TooLarge)?;
        let raw = reader.take(pcm_bytes)?;
        let mut pcm = Vec::new();
        pcm.try_reserve_exact(samples)
            .map_err(|_| SampleError::TooLarge)?;
        for value in raw.as_chunks::<4>().0 {
            pcm.push(f32::from_le_bytes(*value));
        }
        let spec = SampleZoneSpec {
            key_low,
            key_high,
            velocity_low,
            velocity_high,
            root_key,
            sample_rate,
            channels,
            loop_range,
        };
        zones.push(SampleZone::new(spec, pcm)?);
    }
    if !reader.remaining.is_empty() {
        return Err(SampleError::InvalidFormat);
    }
    SampleBank::new(zones)
}
