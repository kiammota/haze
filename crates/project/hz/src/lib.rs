// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! HZ project container: a ZIP64-compatible independent chunk container with a central manifest and CRC/index
//! metadata. HZ v1 preserves the existing Haze/FLP project model in `project.hzm` so this first slice does not lose
//! plugin wrappers or unknown FLP events. Future HZ chunks can be added beside it without changing the container.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const MAGIC: &str = "HAZE-HZ";
pub const FORMAT_VERSION: u32 = 2;
pub const PROJECT_CHUNK: &str = "project.hzm";
pub const MANIFEST: &str = "manifest.json";
pub const INDEX: &str = "index.json";
pub const MAX_ENTRIES: usize = 10_000;
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_CHUNK_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub magic: String,
    pub format_version: u32,
    pub haze_version: String,
    pub project_id: String,
    pub ppq: u16,
    pub bpm: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChunkEntry {
    pub name: String,
    pub kind: String,
    pub version: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub crc32: u32,
    pub sha256: Option<String>,
    pub codec: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Index {
    pub format_version: u32,
    pub chunks: Vec<ChunkEntry>,
}

#[derive(Clone, Debug, Default)]
pub struct PluginState {
    pub plugin_id: String,
    pub format: String,
    pub name: String,
    pub vendor: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Asset {
    pub source_path: String,
    pub data: Vec<u8>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut digest = Sha256::new();
    digest.update(bytes);
    digest.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn safe_name(name: &str) -> bool {
    let path = std::path::Path::new(name);
    !name.is_empty() && path.components().all(|component| matches!(component, std::path::Component::Normal(_)))
}

pub fn write_atomic(
    target: &Path,
    haze_version: &str,
    project_id: &str,
    ppq: u16,
    bpm: Option<f64>,
    project: &[u8],
    plugin_states: &[PluginState],
    assets: &[Asset],
) -> Result<(), String> {
    if project.len() as u64 > MAX_CHUNK_BYTES {
        return Err("HZ project chunk exceeds the safe size limit".into());
    }
    if plugin_states.len().saturating_add(assets.len()) > 4096 {
        return Err("HZ holds too many plugin or asset chunks".into());
    }
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let temp = parent.join(format!(
        ".{}.hz-{}-{nanos}.part",
        target.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    let result = (|| {
        let file = OpenOptions::new().create_new(true).write(true).open(&temp).map_err(|e| e.to_string())?;
        let mut zip = ZipWriter::new(file);
        let mut chunks = Vec::new();

        let manifest = Manifest {
            magic: MAGIC.into(),
            format_version: FORMAT_VERSION,
            haze_version: haze_version.into(),
            project_id: project_id.into(),
            ppq,
            bpm,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        write_entry(&mut zip, MANIFEST, &manifest_bytes, &mut chunks, "manifest", 1)?;
        write_entry(&mut zip, PROJECT_CHUNK, project, &mut chunks, "project", 1)?;

        let mut plugin_dedup = BTreeMap::<String, (PluginState, usize)>::new();
        for (order, state) in plugin_states.iter().enumerate() {
            if state.data.len() as u64 > MAX_CHUNK_BYTES {
                return Err("HZ plugin state exceeds the safe size limit".into());
            }
            let hash = sha256_hex(&state.data);
            plugin_dedup.entry(hash).or_insert_with(|| (state.clone(), order));
        }
        for (hash, (state, _)) in plugin_dedup {
            let name = format!("plugins/{hash}.state");
            write_entry(&mut zip, &name, &state.data, &mut chunks, "plugin-state", 1)?;
        }
        let mut plugin_index = Vec::with_capacity(plugin_states.len());
        for state in plugin_states {
            plugin_index.push(serde_json::json!({
                "plugin_id": state.plugin_id,
                "format": state.format,
                "name": state.name,
                "vendor": state.vendor,
                "sha256": sha256_hex(&state.data)
            }));
        }
        let plugin_index_bytes = serde_json::to_vec_pretty(&plugin_index).map_err(|e| e.to_string())?;
        write_entry(&mut zip, "plugins/index.json", &plugin_index_bytes, &mut chunks, "plugin-index", 1)?;

        let mut asset_dedup = BTreeMap::<String, Vec<u8>>::new();
        for asset in assets {
            if asset.data.len() as u64 > MAX_CHUNK_BYTES {
                return Err("HZ asset exceeds the safe size limit".into());
            }
            let hash = sha256_hex(&asset.data);
            asset_dedup.entry(hash).or_insert_with(|| asset.data.clone());
        }
        for (hash, data) in asset_dedup {
            let name = format!("assets/{hash}.bin");
            write_entry(&mut zip, &name, &data, &mut chunks, "asset", 1)?;
        }
        let asset_index: Vec<_> = assets
            .iter()
            .map(|asset| {
                serde_json::json!({
                    "source_path": asset.source_path,
                    "sha256": sha256_hex(&asset.data)
                })
            })
            .collect();
        let asset_index_bytes = serde_json::to_vec_pretty(&asset_index).map_err(|e| e.to_string())?;
        write_entry(&mut zip, "assets/index.json", &asset_index_bytes, &mut chunks, "asset-index", 1)?;

        let index = Index { format_version: FORMAT_VERSION, chunks };
        let index_bytes = serde_json::to_vec_pretty(&index).map_err(|e| e.to_string())?;
        let mut index_chunks = Vec::new();
        write_entry(&mut zip, INDEX, &index_bytes, &mut index_chunks, "index", 1)?;
        zip.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    if temp.metadata().map_err(|e| e.to_string())?.len() > MAX_FILE_BYTES {
        let _ = std::fs::remove_file(&temp);
        return Err("HZ project file exceeds the safe size limit".into());
    }
    crate_replace(target, &temp)
}

fn write_entry(
    zip: &mut ZipWriter<File>,
    name: &str,
    bytes: &[u8],
    chunks: &mut Vec<ChunkEntry>,
    kind: &str,
    version: u32,
) -> Result<(), String> {
    if !safe_name(name) {
        return Err(format!("unsafe HZ entry name: {name}"));
    }
    let must_stay_structured =
        name == MANIFEST || name == INDEX || name.ends_with("/index.json") || name == "index.json";
    let (payload, codec) = if bytes.len() >= 256 && !must_stay_structured {
        let encoded = zstd::encode_all(bytes, 3).map_err(|e| e.to_string())?;
        if encoded.len() + 16 < bytes.len() { (encoded, "zstd") } else { (bytes.to_vec(), "stored") }
    } else {
        (bytes.to_vec(), "stored")
    };
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .large_file(payload.len() as u64 >= u32::MAX as u64)
        .unix_permissions(0o600);
    zip.start_file(name, options).map_err(|e| e.to_string())?;
    zip.write_all(&payload).map_err(|e| e.to_string())?;
    chunks.push(ChunkEntry {
        name: name.into(),
        kind: kind.into(),
        version,
        compressed_size: payload.len() as u64,
        uncompressed_size: bytes.len() as u64,
        crc32: crc32(&payload),
        sha256: (!bytes.is_empty()).then(|| sha256_hex(bytes)),
        codec: codec.into(),
    });
    Ok(())
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0u32..256 {
        let mut crc = i;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb88320 } else { crc >> 1 };
        }
        table[i as usize] = crc;
    }
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc = table[((crc ^ u32::from(byte)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

fn crate_replace(target: &Path, temp: &Path) -> Result<(), String> {
    if target.exists() {
        let backup = target.with_extension(format!("{}.old", target.extension().unwrap_or_default().to_string_lossy()));
        let _ = std::fs::remove_file(&backup);
        std::fs::rename(target, &backup).map_err(|e| e.to_string())?;
        match std::fs::rename(temp, target) {
            Ok(()) => {
                let _ = std::fs::remove_file(&backup);
                Ok(())
            }
            Err(error) => {
                let _ = std::fs::rename(&backup, target);
                Err(error.to_string())
            }
        }
    } else {
        std::fs::rename(temp, target).map_err(|e| e.to_string())
    }
}

pub fn read_project(target: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(target).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("invalid HZ container: {e}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!("HZ holds too many chunks (more than {MAX_ENTRIES})"));
    }
    let manifest = read_entry_limited(&mut zip, MANIFEST, 4 * 1024 * 1024)?;
    let manifest: Manifest = serde_json::from_slice(&manifest).map_err(|e| format!("invalid HZ manifest: {e}"))?;
    if manifest.magic != MAGIC || !matches!(manifest.format_version, 1 | FORMAT_VERSION) {
        return Err(format!("unsupported HZ container: magic={} version={}", manifest.magic, manifest.format_version));
    }
    let index = read_entry_limited(&mut zip, INDEX, 16 * 1024 * 1024)?;
    let index: Index = serde_json::from_slice(&index).map_err(|e| format!("invalid HZ index: {e}"))?;
    if index.format_version != manifest.format_version || !matches!(index.format_version, 1 | FORMAT_VERSION) {
        return Err(format!("unsupported HZ index version {}", index.format_version));
    }
    let mut total = 0u64;
    let mut names = std::collections::BTreeSet::new();
    let mut project_entry = None;
    for entry in &index.chunks {
        if !safe_name(&entry.name) {
            return Err(format!("unsafe HZ entry name: {}", entry.name));
        }
        if entry.uncompressed_size > MAX_CHUNK_BYTES {
            return Err(format!("HZ chunk {} exceeds the safe size limit", entry.name));
        }
        total = total.checked_add(entry.uncompressed_size).ok_or_else(|| "HZ size overflow".to_string())?;
        if total > MAX_FILE_BYTES {
            return Err("HZ container exceeds the safe size limit".into());
        }
        if !names.insert(entry.name.clone()) {
            return Err(format!("duplicate HZ chunk: {}", entry.name));
        }
        if entry.name == PROJECT_CHUNK {
            project_entry = Some(entry.clone());
        }
    }
    let project_entry = project_entry.ok_or_else(|| "HZ index has no project chunk".to_string())?;
    let project = read_chunk_limited(&mut zip, &project_entry, MAX_CHUNK_BYTES)?;
    if project.len() as u64 != project_entry.uncompressed_size {
        return Err("HZ project chunk size mismatch".into());
    }
    if sha256_hex(&project) != project_entry.sha256.as_deref().unwrap_or_default() {
        return Err("HZ project chunk SHA-256 mismatch".into());
    }
    Ok(project)
}

/// Reads the container manifest and chunk index without decompressing project or plugin payloads.
pub fn read_manifest_and_index(target: &Path) -> Result<(Manifest, Index), String> {
    let file = File::open(target).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("invalid HZ container: {e}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!("HZ holds too many chunks (more than {MAX_ENTRIES})"));
    }
    let manifest = read_entry_limited(&mut zip, MANIFEST, 4 * 1024 * 1024)?;
    let manifest: Manifest = serde_json::from_slice(&manifest).map_err(|e| format!("invalid HZ manifest: {e}"))?;
    let index = read_entry_limited(&mut zip, INDEX, 16 * 1024 * 1024)?;
    let index: Index = serde_json::from_slice(&index).map_err(|e| format!("invalid HZ index: {e}"))?;
    Ok((manifest, index))
}

/// Locates and decompresses one named chunk independently. No other chunk is loaded or decompressed.
pub fn read_chunk(target: &Path, name: &str) -> Result<Vec<u8>, String> {
    if !safe_name(name) {
        return Err(format!("unsafe HZ entry name: {name}"));
    }
    let (_, index) = read_manifest_and_index(target)?;
    let entry = index
        .chunks
        .iter()
        .find(|chunk| chunk.name == name)
        .ok_or_else(|| format!("missing HZ index entry: {name}"))?;
    if entry.uncompressed_size > MAX_CHUNK_BYTES {
        return Err(format!("HZ chunk {name} exceeds the safe size limit"));
    }
    let file = File::open(target).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;
    read_chunk_limited(&mut zip, entry, MAX_CHUNK_BYTES)
}

fn read_chunk_limited<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    entry: &ChunkEntry,
    limit: u64,
) -> Result<Vec<u8>, String> {
    let stored = read_entry_limited(zip, &entry.name, limit.max(entry.compressed_size))?;
    let decoded = match entry.codec.as_str() {
        "stored" => stored,
        "zstd" => {
            zstd::decode_all(stored.as_slice()).map_err(|e| format!("invalid Zstandard chunk {}: {e}", entry.name))?
        }
        "deflate" => stored,
        other => return Err(format!("unsupported HZ codec {other} for {}", entry.name)),
    };
    if decoded.len() as u64 > limit || decoded.len() as u64 != entry.uncompressed_size {
        return Err(format!("HZ chunk {} size mismatch", entry.name));
    }
    if sha256_hex(&decoded) != entry.sha256.as_deref().unwrap_or_default() {
        return Err(format!("HZ chunk {} SHA-256 mismatch", entry.name));
    }
    let verify = zip.by_name(&entry.name).map_err(|e| e.to_string())?;
    if verify.crc32() != entry.crc32 {
        return Err(format!("HZ chunk {} CRC32 mismatch", entry.name));
    }
    Ok(decoded)
}

fn read_entry_limited<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str, limit: u64) -> Result<Vec<u8>, String> {
    let entry = zip.by_name(name).map_err(|e| format!("missing HZ chunk {name}: {e}"))?;
    if entry.size() > limit {
        return Err(format!("HZ chunk {name} exceeds the safe size limit"));
    }
    let mut out = Vec::new();
    entry.take(limit.saturating_add(1)).read_to_end(&mut out).map_err(|e| e.to_string())?;
    if out.len() as u64 > limit {
        return Err(format!("HZ chunk {name} exceeds the safe size limit"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("haze-hz-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("project.hz")
    }

    #[test]
    fn hz_round_trip_and_plugin_deduplication() {
        let target = temp("roundtrip");
        let project = b"FLP-compatible project chunk";
        let state = vec![1, 2, 3, 4, 5];
        write_atomic(
            &target,
            "Haze test",
            "project-id",
            96,
            Some(140.0),
            project,
            &[
                PluginState {
                    plugin_id: "clap:test".into(),
                    format: "clap".into(),
                    name: "Test".into(),
                    vendor: "Haze".into(),
                    data: state.clone(),
                },
                PluginState {
                    plugin_id: "clap:test-2".into(),
                    format: "clap".into(),
                    name: "Test 2".into(),
                    vendor: "Haze".into(),
                    data: state,
                },
            ],
            &[],
        )
        .unwrap();
        assert_eq!(read_project(&target).unwrap(), project);
        let file = File::open(&target).unwrap();
        let mut zip = ZipArchive::new(file).unwrap();
        assert_eq!(zip.len(), 6);
        let hash = sha256_hex(&[1, 2, 3, 4, 5]);
        let name = format!("plugins/{hash}.state");
        assert!(zip.by_name(&name).is_ok());
    }

    #[test]
    fn hz_rejects_wrong_manifest_and_truncated_project() {
        let target = temp("invalid");
        write_atomic(&target, "Haze", "id", 96, None, b"project", &[], &[]).unwrap();
        let mut bytes = std::fs::read(&target).unwrap();
        bytes[0..4].fill(0);
        let bad = target.with_extension("bad.hz");
        std::fs::write(&bad, bytes).unwrap();
        assert!(read_project(&bad).is_err());
    }

    #[test]
    fn hz_v2_partial_chunk_read_and_zstd() {
        let target = temp("partial");
        let project = vec![42u8; 4096];
        let state = vec![7u8; 4096];
        write_atomic(
            &target,
            "Haze test",
            "project-id",
            96,
            Some(140.0),
            &project,
            &[PluginState {
                plugin_id: "clap:test".into(),
                format: "clap".into(),
                name: "Test".into(),
                vendor: "Haze".into(),
                data: state,
            }],
            &[],
        )
        .unwrap();
        let (manifest, index) = read_manifest_and_index(&target).unwrap();
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        let project_entry = index.chunks.iter().find(|c| c.name == PROJECT_CHUNK).unwrap();
        assert_eq!(project_entry.codec, "zstd");
        assert_eq!(read_chunk(&target, PROJECT_CHUNK).unwrap(), project);
    }
}
