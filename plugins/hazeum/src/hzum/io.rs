// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use super::{wire, value, Inspection, Value, ValidationIssue, MAX_FILE_BYTES, HEADER_BYTES};

fn io_error(path: &Path, e: impl std::fmt::Display) -> ValidationIssue {
    ValidationIssue::fatal(path.display().to_string(), "io", e.to_string())
}

/// Reads common metadata only. Support for the header is not a validation or installation guarantee.
pub fn inspect(bytes: &[u8]) -> Result<Inspection, ValidationIssue> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(ValidationIssue::fatal(
            "$",
            "file_limit",
            "HZUM exceeds 256 MiB",
        ));
    }
    let header = wire::header(bytes)?;
    let supported = header.version.major == 1 && header.flags == 0;
    let body = value::decode(&bytes[HEADER_BYTES..], true)?;
    let Value::Map(body) = body else {
        return Err(ValidationIssue::fatal("$", "field_type", "Expected a map"));
    };
    let id = match body.get("id") {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    let name = match body.get("meta") {
        Some(Value::Map(meta)) => match meta.get("name") {
            Some(Value::String(s)) => Some(s.clone()),
            _ => None,
        },
        _ => None,
    };
    Ok(Inspection {
        header,
        supported,
        id,
        name,
    })
}

/// Reads a bounded file, accounting for a file growing between stat and read.
pub fn read(path: &Path) -> Result<super::Decoded, ValidationIssue> {
    let file = File::open(path).map_err(|e| io_error(path, e))?;
    if file.metadata().map_err(|e| io_error(path, e))?.len() > MAX_FILE_BYTES as u64 {
        return Err(ValidationIssue::fatal(
            path.display().to_string(),
            "file_limit",
            "HZUM exceeds 256 MiB",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| io_error(path, e))?;
    wire::decode_owned(bytes)
}

struct Temp(Option<PathBuf>);
impl Drop for Temp {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

/// Validates before creating a unique same-directory file. A failed write or rename leaves
/// the destination intact; the temporary file is removed on every failure path.
pub fn write_atomic(path: &Path, container: &super::Container) -> Result<(), ValidationIssue> {
    write_atomic_impl(path, container, true)
}

/// Publish a complete file without replacing an existing destination, including
/// one created concurrently. The filesystem must support same-directory hard links.
pub fn write_atomic_new(path: &Path, container: &super::Container) -> Result<(), ValidationIssue> {
    write_atomic_impl(path, container, false)
}

fn write_atomic_impl(
    path: &Path,
    container: &super::Container,
    replace: bool,
) -> Result<(), ValidationIssue> {
    let bytes = super::encode(container)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut opened = None;
    for _ in 0..16 {
        let temp = parent.join(format!(".hazeum-{}.tmp", super::new_id()));
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => {
                opened = Some((Temp(Some(temp)), file));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_error(&temp, e)),
        }
    }
    let (mut temp, mut file) = opened.ok_or_else(|| {
        ValidationIssue::fatal(
            path.display().to_string(),
            "temp",
            "Cannot create unique temporary file",
        )
    })?;
    let temp_path = temp.0.as_ref().expect("owned temporary file");
    let written = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    written.map_err(|e| io_error(temp_path, e))?;
    if replace {
        fs::rename(temp_path, path).map_err(|e| io_error(path, e))?;
        temp.0.take();
    } else {
        // Linking a synced temporary file is atomic and never replaces an
        // existing name. A preflight existence check would race other writers.
        fs::hard_link(temp_path, path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                ValidationIssue::fatal(
                    path.display().to_string(),
                    "already_exists",
                    "Destination already exists",
                )
            } else {
                io_error(path, e)
            }
        })?;
        // The destination now owns a link to the complete file. Remove the
        // temporary name before syncing its directory.
        drop(temp);
    }
    // Directory syncing is not supported on every platform/filesystem.
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// Lightweight metadata-only summary of a single preset inside an `.hzum` bank.
/// Indexed without decoding or materializing wavetable or multisample blobs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankPresetSummary {
    pub id: String,
    pub name: String,
    pub category: String,
    pub tags: Vec<String>,
    pub content_hash: String,
}

/// Lightweight metadata-only index of an `.hzum` bank container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankIndex {
    pub id: String,
    pub name: String,
    pub categories: Vec<String>,
    pub presets: Vec<BankPresetSummary>,
}

/// Indexes container and preset metadata from an `.hzum` byte slice without
/// decoding the `presets` payloads or `resources` binary blobs.
pub fn inspect_bank(bytes: &[u8]) -> Result<BankIndex, ValidationIssue> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(ValidationIssue::fatal(
            "$",
            "file_limit",
            "HZUM exceeds 256 MiB",
        ));
    }
    let header = wire::header(bytes)?;
    if header.version.major != 1 || header.flags != 0 {
        return Err(ValidationIssue::fatal(
            "schema_version",
            "unsupported",
            "Unsupported HZUM header",
        ));
    }
    let body = value::decode(&bytes[HEADER_BYTES..], true)?;
    let Value::Map(body) = body else {
        return Err(ValidationIssue::fatal("$", "field_type", "Expected a map"));
    };
    let id = match body.get("id") {
        Some(Value::String(s)) => s.clone(),
        _ => {
            return Err(ValidationIssue::fatal(
                "id",
                "missing_field",
                "Missing container id",
            ));
        }
    };
    let name = match body.get("meta") {
        Some(Value::Map(meta)) => match meta.get("name") {
            Some(Value::String(s)) => s.clone(),
            _ => {
                return Err(ValidationIssue::fatal(
                    "meta.name",
                    "missing_field",
                    "Missing container name",
                ));
            }
        },
        _ => {
            return Err(ValidationIssue::fatal(
                "meta",
                "missing_field",
                "Missing container meta",
            ));
        }
    };
    let mut cat_map = std::collections::BTreeMap::<String, String>::new();
    let mut categories = Vec::new();
    if let Some(Value::Array(cats)) = body.get("categories") {
        for cat in cats {
            if let Value::Map(m) = cat
                && let (Some(Value::String(cid)), Some(Value::String(cname))) =
                    (m.get("id"), m.get("name"))
            {
                cat_map.insert(cid.clone(), cname.clone());
                categories.push(cname.clone());
            }
        }
    }
    let mut presets = Vec::new();
    if let Some(Value::Array(entries)) = body.get("index") {
        for entry in entries {
            let Value::Map(m) = entry else { continue };
            let (Some(Value::String(pid)), Some(Value::String(pname)), Some(Value::String(hash))) =
                (m.get("preset_id"), m.get("name"), m.get("content_hash"))
            else {
                continue;
            };
            let category = match m.get("category_id") {
                Some(Value::String(cid)) => cat_map
                    .get(cid)
                    .cloned()
                    .unwrap_or_else(|| "Uncategorized".into()),
                _ => "Uncategorized".into(),
            };
            let tags = match m.get("tags") {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(|v| {
                        if let Value::String(s) = v {
                            Some(s.clone())
                        } else {
                            None
                        }
                    })
                    .collect(),
                _ => Vec::new(),
            };
            presets.push(BankPresetSummary {
                id: pid.clone(),
                name: pname.clone(),
                category,
                tags,
                content_hash: hash.clone(),
            });
        }
    }
    Ok(BankIndex {
        id,
        name,
        categories,
        presets,
    })
}
