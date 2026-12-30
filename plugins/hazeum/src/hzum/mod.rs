// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Bounded, canonical HZUM exchange containers. All I/O, validation and table construction
//! belong on a non-audio thread.

mod value;
mod model;
mod wire;
pub mod resource;
mod prepare;
mod io;
mod registry;
mod shapes;
mod sources;

pub use value::{Map, Value};
pub use model::*;
pub use prepare::{
    prepare_preset, validate_preset, validate_preset_with_resources, validate_resources,
    validate_selected_resources, ParameterRegistry, PreparedPreset, ValidatedResources,
};
pub use registry::{capture, capture_preset, capture_preset_with, WaveRegistry};
pub use io::{
    inspect, inspect_bank, read, write_atomic, write_atomic_new, BankIndex, BankPresetSummary,
};
pub use wire::{decode, encode};

pub const MAX_FILE_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_RESOURCE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_RAW_RESOURCES: u64 = 1024 * 1024 * 1024;
pub const MAX_PRESETS: usize = 10_000;
pub const MAX_TAGS: usize = 64;
pub const MAX_STRING_BYTES: usize = 4096;
pub const MAX_DEPTH: usize = 32;
pub const HEADER_BYTES: usize = 8;
pub const ZERO_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Fatal,
    ItemRejected,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationIssue {
    pub severity: Severity,
    pub path: String,
    pub code: &'static str,
    pub message: String,
}

impl ValidationIssue {
    pub fn fatal(path: impl Into<String>, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Fatal,
            path: path.into(),
            code,
            message: message.into(),
        }
    }
    pub fn rejected(
        path: impl Into<String>,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: Severity::ItemRejected,
            path: path.into(),
            code,
            message: message.into(),
        }
    }
    pub fn warning(
        path: impl Into<String>,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: Severity::Warning,
            path: path.into(),
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ValidationIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({}): {}", self.path, self.code, self.message)
    }
}
impl std::error::Error for ValidationIssue {}

pub fn valid_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id)
}
pub fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[cfg(test)]
mod tests;

/// Migrate the legacy single-table Hazeum section in schema 1.0 to the
/// versioned multi-slot section in 1.1. Newer compatible files retain their version.
pub fn migrate(bytes: &[u8]) -> Result<Container, ValidationIssue> {
    let header = wire::header(bytes)?;
    if header.version.major != 1 {
        return Err(ValidationIssue::fatal(
            "schema_version",
            "migration_unavailable",
            "No migration exists for this major version",
        ));
    }
    let decoded = decode(bytes)?;
    if decoded
        .issues
        .iter()
        .any(|issue| issue.code == "container_hash")
    {
        return Err(ValidationIssue::fatal(
            "integrity.container_hash",
            "container_hash",
            "Cannot migrate a container with invalid integrity",
        ));
    }
    let mut container = decoded.into_container()?;
    if container.version.minor == 0 {
        for preset in &mut container.presets {
            if let Some(old) = preset.sections.remove("wavetable") {
                if preset.sections.contains_key("wavetables") {
                    return Err(ValidationIssue::rejected(
                        "sections",
                        "migration_conflict",
                        "Both legacy and multi-slot sections are present",
                    ));
                }
                let Value::Map(mut old) = old else {
                    return Err(ValidationIssue::rejected(
                        "sections.wavetable",
                        "migration",
                        "Expected a legacy wavetable map",
                    ));
                };
                let Some(Value::String(hash)) = old.remove("resource") else {
                    return Err(ValidationIssue::rejected(
                        "sections.wavetable",
                        "migration",
                        "Missing legacy resource",
                    ));
                };
                if !valid_hash(&hash)
                    || !preset.resources.contains(&hash)
                    || !container
                        .resources
                        .get(&hash)
                        .is_some_and(|r| r.kind == ResourceKind::Wavetable)
                    || !matches!(old.get("version"), Some(Value::UInt(1)))
                    || old.contains_key("slots")
                {
                    return Err(ValidationIssue::rejected(
                        "sections.wavetable",
                        "migration",
                        "Invalid legacy wavetable section",
                    ));
                }
                let slots = Map::from([("Legacy".into(), Value::String(hash))]);
                old.insert("slots".into(), Value::Map(slots));
                preset.sections.insert("wavetables".into(), Value::Map(old));
            }
            if let Some(shapes) = preset.sections.get("lfo_shapes") {
                shapes::decode_shapes(shapes)?;
            } else {
                // The 1.0 synthesizer used the factory LFO curves when no custom
                // shape section was present. Materialize that behavior in 1.1.
                preset.set_shapes(&crate::shapes::ShapeBank::default())?;
            }
            preset.content_hash = preset.computed_hash()?;
        }
        container.version.minor = 1;
    }
    Ok(container)
}
