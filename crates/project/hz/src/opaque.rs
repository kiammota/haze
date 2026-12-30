// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Preserves optional chunks without interpreting their codecs or retaining large payloads in RAM.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Mutex};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use crate::{ChunkEntry, MAX_CHUNK_BYTES, PROJECT_CHUNK, safe_name};

#[derive(Clone, Debug)]
pub struct OpaqueChunk {
    pub(crate) entry: ChunkEntry,
    payload: Arc<Mutex<File>>,
    offset: u64,
    zip_deflated: bool,
}

/// All chunks share one anonymous temporary file, regardless of their count.
#[derive(Default)]
pub(crate) struct Spool {
    file: Option<Arc<Mutex<File>>>,
}

fn hash_filename(name: &str, prefix: &str, extensions: &[&str]) -> bool {
    let Some(name) = name.strip_prefix(prefix) else {
        return false;
    };
    let Some((hash, extension)) = name.split_once('.') else {
        return false;
    };
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        && extensions.contains(&extension)
}

pub(crate) fn is_managed(entry: &ChunkEntry) -> bool {
    let name = entry.name.as_str();
    matches!(
        name,
        "manifest.json" | "index.json" | PROJECT_CHUNK | "plugins/index.json" | "assets/index.json"
    ) || matches!(name, "model/patterns.hzn" | "model/automations.hza")
        && entry.version == 1
        && matches!(entry.codec.as_str(), "stored" | "zstd" | "deflate")
        || entry.kind == "metadata"
            && name.starts_with("meta/")
            && name.ends_with(".json")
            && matches!(entry.codec.as_str(), "stored" | "zstd" | "deflate")
        || entry.kind == "plugin-state" && hash_filename(name, "plugins/", &["state"])
        || entry.kind == "asset" && hash_filename(name, "assets/", &["flac", "wav", "raw", "bin"])
}

impl Spool {
    /// Spools an asset without interpreting its contents. Stored ZIP entries are read raw so
    /// a damaged payload can survive a save with its original HZ integrity information.
    pub(crate) fn read_asset<R: Read + Seek>(
        &mut self,
        archive: &mut ZipArchive<R>,
        entry: &ChunkEntry,
        cancelled: &impl Fn() -> bool,
    ) -> Result<OpaqueChunk, String> {
        let index = archive
            .index_for_name(&entry.name)
            .ok_or_else(|| format!("Missing asset {}", entry.name))?;
        let method = archive
            .by_index_raw(index)
            .map_err(|error| error.to_string())?
            .compression();
        if method != CompressionMethod::Stored {
            return self.read_opaque(archive, entry, cancelled);
        }
        let mut source = archive
            .by_index_raw(index)
            .map_err(|error| error.to_string())?;
        if source.size() != entry.compressed_size || entry.compressed_size > MAX_CHUNK_BYTES {
            return Err(format!("Invalid HZ asset size for {}", entry.name));
        }
        let payload = match &self.file {
            Some(file) => file.clone(),
            None => {
                let file = tempfile::tempfile()
                    .map_err(|error| format!("Could not spool HZ asset: {error}"))?;
                let file = Arc::new(Mutex::new(file));
                self.file = Some(file.clone());
                file
            }
        };
        let mut file = payload
            .lock()
            .map_err(|_| "HZ asset lock poisoned".to_string())?;
        let offset = file
            .seek(SeekFrom::End(0))
            .map_err(|error| error.to_string())?;
        let mut buffer = [0u8; 64 * 1024];
        let mut copied = 0u64;
        loop {
            if cancelled() {
                return Err("Project opening cancelled".into());
            }
            let count = source
                .read(&mut buffer)
                .map_err(|error| error.to_string())?;
            if count == 0 {
                break;
            }
            copied += count as u64;
            if copied > entry.compressed_size {
                return Err(format!("HZ asset {} size mismatch", entry.name));
            }
            file.write_all(&buffer[..count])
                .map_err(|error| error.to_string())?;
        }
        if copied != entry.compressed_size {
            return Err(format!("HZ asset {} size mismatch", entry.name));
        }
        drop(file);
        Ok(OpaqueChunk {
            entry: entry.clone(),
            payload,
            offset,
            zip_deflated: false,
        })
    }

    pub(crate) fn read_opaque<R: Read + Seek>(
        &mut self,
        archive: &mut ZipArchive<R>,
        entry: &ChunkEntry,
        cancelled: &impl Fn() -> bool,
    ) -> Result<OpaqueChunk, String> {
        if !safe_name(&entry.name)
            || entry.compressed_size > MAX_CHUNK_BYTES
            || entry.uncompressed_size > MAX_CHUNK_BYTES
        {
            return Err(format!("Invalid optional HZ chunk {}", entry.name));
        }
        let mut source = archive
            .by_name(&entry.name)
            .map_err(|error| error.to_string())?;
        if source.size() != entry.compressed_size || source.crc32() != entry.crc32 {
            return Err(format!(
                "Optional HZ chunk {} size or CRC mismatch",
                entry.name
            ));
        }
        let zip_deflated = match source.compression() {
            CompressionMethod::Stored => false,
            CompressionMethod::Deflated => true,
            method => {
                return Err(format!(
                    "Unsupported ZIP compression {method:?} for {}",
                    entry.name
                ));
            }
        };
        let payload = match &self.file {
            Some(file) => file.clone(),
            None => {
                let file = tempfile::tempfile()
                    .map_err(|error| format!("Could not spool optional HZ chunk: {error}"))?;
                let file = Arc::new(Mutex::new(file));
                self.file = Some(file.clone());
                file
            }
        };
        let mut file = payload
            .lock()
            .map_err(|_| "Optional HZ chunk lock poisoned".to_string())?;
        let offset = file
            .seek(SeekFrom::End(0))
            .map_err(|error| error.to_string())?;
        // Reading to EOF validates the ZIP CRC. Check cancellation between bounded reads.
        let mut buffer = [0u8; 64 * 1024];
        let mut copied = 0u64;
        loop {
            if cancelled() {
                return Err("Project opening cancelled".into());
            }
            let count = source.read(&mut buffer).map_err(|error| {
                format!("Could not read optional HZ chunk {}: {error}", entry.name)
            })?;
            if count == 0 {
                break;
            }
            copied += count as u64;
            if copied > entry.compressed_size {
                return Err(format!("Optional HZ chunk {} size mismatch", entry.name));
            }
            file.write_all(&buffer[..count])
                .map_err(|error| format!("Could not spool optional HZ chunk: {error}"))?;
        }
        if copied != entry.compressed_size {
            return Err(format!("Optional HZ chunk {} size mismatch", entry.name));
        }
        drop(file);
        Ok(OpaqueChunk {
            entry: entry.clone(),
            payload,
            offset,
            zip_deflated,
        })
    }
}

pub(crate) fn write_opaque(
    zip: &mut ZipWriter<File>,
    chunk: &OpaqueChunk,
    entries: &mut Vec<ChunkEntry>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    write_opaque_inner(zip, chunk, entries, cancelled, false)
}

pub(crate) fn write_asset(
    zip: &mut ZipWriter<File>,
    chunk: &OpaqueChunk,
    entries: &mut Vec<ChunkEntry>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    write_opaque_inner(zip, chunk, entries, cancelled, true)
}

fn write_opaque_inner(
    zip: &mut ZipWriter<File>,
    chunk: &OpaqueChunk,
    entries: &mut Vec<ChunkEntry>,
    cancelled: &dyn Fn() -> bool,
    asset: bool,
) -> Result<(), String> {
    let entry = &chunk.entry;
    if !safe_name(&entry.name)
        || if asset {
            entry.kind != "asset"
                || !hash_filename(&entry.name, "assets/", &["flac", "wav", "raw", "bin"])
        } else {
            is_managed(entry)
        }
        || entry.compressed_size > MAX_CHUNK_BYTES
    {
        return Err(format!("Invalid optional HZ chunk {}", entry.name));
    }
    let mut payload = chunk
        .payload
        .lock()
        .map_err(|_| "Optional HZ chunk lock poisoned".to_string())?;
    payload
        .seek(SeekFrom::Start(chunk.offset))
        .map_err(|error| error.to_string())?;
    let options = SimpleFileOptions::default()
        .compression_method(if chunk.zip_deflated {
            CompressionMethod::Deflated
        } else {
            CompressionMethod::Stored
        })
        .large_file(entry.compressed_size >= u32::MAX as u64)
        .unix_permissions(0o600)
        .last_modified_time(DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0).unwrap_or_default());
    zip.start_file(&entry.name, options)
        .map_err(|error| error.to_string())?;
    let copied = crate::copy_cancelled(
        &mut (&mut *payload).take(entry.compressed_size),
        zip,
        cancelled,
    )?;
    if copied != entry.compressed_size {
        return Err(format!("Optional HZ chunk {} size mismatch", entry.name));
    }
    entries.push(entry.clone());
    Ok(())
}
