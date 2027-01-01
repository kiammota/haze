// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Encoding of the native Haze project payload.

use crate::document::{MAGIC, VERSION};
use crate::settings::Settings;

#[derive(serde::Serialize)]
struct VersionOneRef<'a> {
    project: &'a model::Project,
    settings: &'a Settings,
}

/// Encodes the project and its application settings in the native format.
pub fn encode(project: &model::Project, settings: &Settings) -> Result<Vec<u8>, String> {
    crate::document::validate(project)?;
    let body = postcard::to_allocvec(&VersionOneRef { project, settings })
        .map_err(|error| format!("Could not encode Haze project: {error}"))?;
    let mut bytes = Vec::with_capacity(MAGIC.len() + 4 + body.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&body);
    if bytes.len() as u64 > crate::limits::LIMITS.max_project_chunk_bytes {
        return Err("Haze project exceeds the safe size limit".into());
    }
    Ok(bytes)
}
