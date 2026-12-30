// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Hazeum's raw wavetable resource. Samples are little-endian IEEE float32, frame-major.

use dsp::wavetable::{Wavetable, MAX_FRAMES, MAX_SOURCE_AMPLITUDE, TABLE_SIZE};
use super::ValidationIssue;

const MAGIC: &[u8; 4] = b"HZWT";
const VERSION: u16 = 1;
const HEADER: usize = 12;

fn invalid(code: &'static str, message: impl Into<String>) -> ValidationIssue {
    ValidationIssue::rejected("wavetable", code, message)
}

pub fn encode_wavetable(table: &Wavetable) -> Result<Vec<u8>, ValidationIssue> {
    if table.is_empty() || table.len() > MAX_FRAMES {
        return Err(invalid("frame_count", "Invalid frame count"));
    }
    let size = HEADER + table.len() * TABLE_SIZE * 4;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(table.len() as u16).to_le_bytes());
    out.extend_from_slice(&(TABLE_SIZE as u32).to_le_bytes());
    for i in 0..table.len() {
        let frame = table
            .frame(i)
            .ok_or_else(|| invalid("frame", "Missing frame"))?;
        if frame.len() != TABLE_SIZE {
            return Err(invalid("frame_size", "Invalid frame size"));
        }
        for &sample in frame {
            check_sample(sample)?;
            out.extend_from_slice(&sample.to_le_bytes());
        }
    }
    Ok(out)
}

fn check_sample(sample: f32) -> Result<(), ValidationIssue> {
    if !sample.is_finite() || sample.abs() > MAX_SOURCE_AMPLITUDE {
        return Err(invalid("sample", "Non-finite or unsafe wavetable sample"));
    }
    Ok(())
}

fn dimensions(bytes: &[u8]) -> Result<usize, ValidationIssue> {
    if bytes.len() < HEADER || &bytes[..4] != MAGIC {
        return Err(invalid("header", "Invalid HZWT header"));
    }
    let version = u16::from_le_bytes(bytes[4..6].try_into().unwrap());
    let frames = usize::from(u16::from_le_bytes(bytes[6..8].try_into().unwrap()));
    let size = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if version != VERSION {
        return Err(invalid("version", "Unsupported HZWT version"));
    }
    if !(1..=MAX_FRAMES).contains(&frames) || size != TABLE_SIZE {
        return Err(invalid("dimensions", "Invalid HZWT dimensions"));
    }
    let expected = frames
        .checked_mul(size)
        .and_then(|n| n.checked_mul(4))
        .and_then(|n| n.checked_add(HEADER))
        .ok_or_else(|| invalid("length", "HZWT length overflow"))?;
    if bytes.len() != expected {
        return Err(invalid("length", "HZWT length mismatch"));
    }
    Ok(frames)
}

/// Validates all samples without allocating or building FFT tables.
pub fn validate_wavetable(bytes: &[u8]) -> Result<(), ValidationIssue> {
    dimensions(bytes)?;
    for b in bytes[HEADER..].as_chunks::<4>().0 {
        check_sample(f32::from_le_bytes(*b))?;
    }
    Ok(())
}

/// Builds a playback table off the audio thread.
pub fn decode_wavetable(bytes: &[u8]) -> Result<Wavetable, ValidationIssue> {
    let frames = dimensions(bytes)?;
    validate_wavetable(bytes)?;
    let samples: Vec<f32> = bytes[HEADER..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let periods: Vec<&[f32]> = samples
        .as_chunks::<TABLE_SIZE>()
        .0
        .iter()
        .take(frames)
        .map(|p| &p[..])
        .collect();
    Wavetable::from_frames(&periods).map_err(|e| invalid("table", e.to_string()))
}
