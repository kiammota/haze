// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Non-real-time RIFF/WAVE import for mono and stereo PCM and float samples.

use super::{MAX_BANK_BYTES, SampleError, SampleZone, SampleZoneSpec};

struct Format {
    encoding: u16,
    channels: u16,
    sample_rate: u32,
    bytes_per_sample: usize,
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, SampleError> {
    let data = bytes
        .get(offset..offset.checked_add(2).ok_or(SampleError::InvalidFormat)?)
        .ok_or(SampleError::InvalidFormat)?;
    Ok(u16::from_le_bytes(
        data.try_into().map_err(|_| SampleError::InvalidFormat)?,
    ))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, SampleError> {
    let data = bytes
        .get(offset..offset.checked_add(4).ok_or(SampleError::InvalidFormat)?)
        .ok_or(SampleError::InvalidFormat)?;
    Ok(u32::from_le_bytes(
        data.try_into().map_err(|_| SampleError::InvalidFormat)?,
    ))
}

fn format(bytes: &[u8]) -> Result<Format, SampleError> {
    if bytes.len() < 16 {
        return Err(SampleError::InvalidFormat);
    }
    let mut encoding = u16_at(bytes, 0)?;
    let channels = u16_at(bytes, 2)?;
    let sample_rate = u32_at(bytes, 4)?;
    let block_align = usize::from(u16_at(bytes, 12)?);
    let bits = u16_at(bytes, 14)?;
    if encoding == 0xfffe {
        // WAVE_FORMAT_EXTENSIBLE with a PCM or IEEE float subtype.
        if bytes.len() < 40 || u16_at(bytes, 16)? < 22 || u16_at(bytes, 18)? != bits {
            return Err(SampleError::UnsupportedFormat);
        }
        let guid_tail = [0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71];
        // The first DWORD contains the format tag; the remaining 12 bytes
        // identify the standard WAVE subtype GUID.
        if bytes[26..28] != [0, 0] || bytes[28..40] != guid_tail {
            return Err(SampleError::UnsupportedFormat);
        }
        encoding = u16_at(bytes, 24)?;
    }
    let bytes_per_sample = match (encoding, bits) {
        (1, 8 | 16 | 24 | 32) | (3, 32) => usize::from(bits / 8),
        _ => return Err(SampleError::UnsupportedFormat),
    };
    if !matches!(channels, 1 | 2) {
        return Err(SampleError::UnsupportedFormat);
    }
    if block_align != usize::from(channels) * bytes_per_sample || sample_rate == 0 {
        return Err(SampleError::InvalidFormat);
    }
    Ok(Format {
        encoding,
        channels,
        sample_rate,
        bytes_per_sample,
    })
}

fn sample(bytes: &[u8], encoding: u16) -> Result<f32, SampleError> {
    match (encoding, bytes) {
        (1, [v]) => Ok((f32::from(*v) - 128.0) / 128.0),
        (1, [a, b]) => Ok(f32::from(i16::from_le_bytes([*a, *b])) / 32_768.0),
        (1, [a, b, c]) => {
            let raw = i32::from_le_bytes([*a, *b, *c, 0]);
            let signed = (raw << 8) >> 8;
            Ok(signed as f32 / 8_388_608.0)
        }
        (1, [a, b, c, d]) => Ok(i32::from_le_bytes([*a, *b, *c, *d]) as f32 / 2_147_483_648.0),
        (3, [a, b, c, d]) => Ok(f32::from_le_bytes([*a, *b, *c, *d])),
        _ => Err(SampleError::UnsupportedFormat),
    }
}

/// Read the first forward loop in a standard sampler chunk. Its end is
/// inclusive in WAVE, while the player uses an exclusive end.
fn forward_loop(bytes: &[u8]) -> Result<Option<std::ops::Range<usize>>, SampleError> {
    if bytes.len() < 36 {
        return Err(SampleError::InvalidFormat);
    }
    let count = u32_at(bytes, 28)? as usize;
    let length = count
        .checked_mul(24)
        .and_then(|n| n.checked_add(36))
        .ok_or(SampleError::InvalidFormat)?;
    if length > bytes.len() {
        return Err(SampleError::InvalidFormat);
    }
    for entry in bytes[36..length].as_chunks::<24>().0 {
        if u32_at(entry, 4)? == 0 {
            let start = u32_at(entry, 8)? as usize;
            let end = (u32_at(entry, 12)? as usize)
                .checked_add(1)
                .ok_or(SampleError::InvalidFormat)?;
            return Ok(Some(start..end));
        }
    }
    Ok(None)
}

pub(super) fn decode(bytes: &[u8], mut spec: SampleZoneSpec) -> Result<SampleZone, SampleError> {
    if bytes.len() > MAX_BANK_BYTES {
        return Err(SampleError::TooLarge);
    }
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(SampleError::InvalidFormat);
    }
    let end = (u32_at(bytes, 4)? as usize)
        .checked_add(8)
        .ok_or(SampleError::InvalidFormat)?;
    if end < 12 || end > bytes.len() {
        return Err(SampleError::InvalidFormat);
    }
    let mut offset = 12;
    let mut fmt = None;
    let mut pcm = None;
    let mut loop_range = None;
    while offset < end {
        let header_end = offset.checked_add(8).ok_or(SampleError::InvalidFormat)?;
        if header_end > end {
            return Err(SampleError::InvalidFormat);
        }
        let length = u32_at(bytes, offset + 4)? as usize;
        let chunk_end = header_end
            .checked_add(length)
            .ok_or(SampleError::InvalidFormat)?;
        if chunk_end > end {
            return Err(SampleError::InvalidFormat);
        }
        let chunk = &bytes[header_end..chunk_end];
        match &bytes[offset..offset + 4] {
            b"fmt " if fmt.is_none() => fmt = Some(format(chunk)?),
            b"data" if pcm.is_none() => pcm = Some(chunk),
            b"smpl" if loop_range.is_none() && spec.loop_range.is_none() => {
                loop_range = forward_loop(chunk)?
            }
            _ => {}
        }
        offset = chunk_end
            .checked_add(length & 1)
            .ok_or(SampleError::InvalidFormat)?;
        if offset > end {
            return Err(SampleError::InvalidFormat);
        }
    }
    let fmt = fmt.ok_or(SampleError::InvalidFormat)?;
    let pcm = pcm.ok_or(SampleError::InvalidFormat)?;
    let block_size = usize::from(fmt.channels) * fmt.bytes_per_sample;
    if pcm.is_empty() || !pcm.len().is_multiple_of(block_size) {
        return Err(SampleError::InvalidFormat);
    }
    let count = pcm.len() / fmt.bytes_per_sample;
    if count > (MAX_BANK_BYTES - super::codec::HEADER_BYTES - super::codec::ZONE_BYTES) / 4 {
        return Err(SampleError::TooLarge);
    }
    let mut decoded = Vec::new();
    decoded
        .try_reserve_exact(count)
        .map_err(|_| SampleError::TooLarge)?;
    for value in pcm.chunks_exact(fmt.bytes_per_sample) {
        decoded.push(sample(value, fmt.encoding)?);
    }
    spec.sample_rate = f64::from(fmt.sample_rate);
    spec.channels = fmt.channels as u8;
    if spec.loop_range.is_none() {
        spec.loop_range = loop_range;
    }
    SampleZone::new(spec, decoded)
}
