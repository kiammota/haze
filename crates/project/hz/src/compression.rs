// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::error::HzError;
use std::io::{Read, Write};

pub fn encode_zstd(
    bytes: &[u8],
    level: i32,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let mut encoder =
        zstd::stream::write::Encoder::new(Vec::new(), level).map_err(|error| error.to_string())?;
    for chunk in bytes.chunks(64 * 1024) {
        crate::check_cancelled(cancelled)?;
        encoder
            .write_all(chunk)
            .map_err(|error| error.to_string())?;
    }
    crate::check_cancelled(cancelled)?;
    encoder.finish().map_err(|error| error.to_string())
}

pub fn decode_zstd(stored: &[u8], limit: u64, name: &str) -> Result<Vec<u8>, HzError> {
    let decoder = zstd::stream::read::Decoder::new(stored)
        .map_err(|error| HzError::Malformed(format!("invalid Zstandard chunk {name}: {error}")))?;
    let mut decoded = Vec::new();
    decoder
        .take(limit.saturating_add(1))
        .read_to_end(&mut decoded)
        .map_err(|error| HzError::Malformed(format!("invalid Zstandard chunk {name}: {error}")))?;
    if decoded.len() as u64 > limit {
        return Err(HzError::LimitExceeded(format!(
            "chunk {name} exceeds decompressed limit"
        )));
    }
    Ok(decoded)
}
