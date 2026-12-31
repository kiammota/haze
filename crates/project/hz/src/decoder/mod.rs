// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Decoding of the native Haze project payload.

use bincode::Options;

use crate::document::{Document, MAGIC, VERSION, VersionOne};

/// Decodes a native project, rejecting unsupported versions and trailing data.
pub fn decode(bytes: &[u8]) -> Result<Document, String> {
    if bytes.len() as u64 > crate::limits::LIMITS.max_project_chunk_bytes {
        return Err("Haze project exceeds the safe size limit".into());
    }
    let body = bytes
        .strip_prefix(MAGIC)
        .ok_or("Invalid Haze project signature")?;
    let version_bytes = body.get(..4).ok_or("Truncated Haze project version")?;
    let version = u32::from_le_bytes(version_bytes.try_into().expect("four bytes"));
    let body = &body[4..];
    let document: VersionOne = match version {
        VERSION => bincode::DefaultOptions::new()
            .with_fixint_encoding()
            .with_little_endian()
            .with_limit(crate::limits::LIMITS.max_project_chunk_bytes)
            .reject_trailing_bytes()
            .deserialize(body)
            .map_err(|error| format!("Invalid Haze project: {error}"))?,
        _ => return Err(format!("Unsupported Haze project version {version}")),
    };
    crate::document::validate(&document.project)?;
    Ok(Document {
        project: document.project,
        settings: document.settings,
    })
}
