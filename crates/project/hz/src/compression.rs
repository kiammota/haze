// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::error::HzError;
use std::io::Read;

pub fn encode_zstd(bytes: &[u8], level: i32) -> Result<Vec<u8>, HzError> {
    zstd::encode_all(bytes, level).map_err(|error| HzError::Malformed(format!("Zstandard encoding failed: {error}")))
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
        return Err(HzError::LimitExceeded(format!("chunk {name} exceeds decompressed limit")));
    }
    Ok(decoded)
}
