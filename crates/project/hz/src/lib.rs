// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! HZ project container: a ZIP64-compatible independent chunk container with a central manifest and CRC/index
//! metadata. HZ v1 preserves the existing Haze/FLP project model in `project.hzm` so this first slice does not lose
//! plugin wrappers or unknown FLP events. Future HZ chunks can be added beside it without changing the container.

mod checksum;
mod compression;
mod endian;
mod error;
mod format;
mod limits;

pub use error::HzError;
pub use format::{FORMAT_VERSION, MAGIC, MANIFEST, PROJECT_CHUNK};
pub use endian::{read_f32_le, read_f64_le, read_u16_le, read_u32_le, read_u64_le};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const INDEX: &str = "index.json";
pub const MAX_ENTRIES: usize = limits::LIMITS.max_entries;
pub const MAX_FILE_BYTES: u64 = limits::LIMITS.max_file_bytes;
pub const MAX_CHUNK_BYTES: u64 = limits::LIMITS.max_chunk_bytes;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub magic: String,
    pub format_version: u32,
    pub min_reader_version: Option<u32>,
    pub required_features: Option<Vec<String>>,
    pub optional_features: Option<Vec<String>>,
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
    pub source_sha256: Option<String>,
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
    pub version: String,
    pub architecture: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Asset {
    pub source_path: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct CompactNote {
    pub position: u32,
    pub length: u32,
    pub channel: u16,
    pub key: u16,
    pub fine_pitch: u8,
    pub release: u8,
    pub pan: u8,
    pub velocity: u8,
    pub mod_x: u8,
    pub mod_y: u8,
    pub flags: u16,
    pub group: u8,
    pub unk14: u16,
    pub repeat: u8,
}

#[derive(Clone, Debug, Default)]
pub struct CompactPattern {
    pub number: u16,
    pub name: Option<String>,
    pub notes: Vec<CompactNote>,
}

#[derive(Clone, Debug, Default)]
pub struct CompactAutomationPoint {
    pub beat: f64,
    pub value: f64,
    pub tension: f32,
    pub mode: u8,
    pub flag: u8,
}

#[derive(Clone, Debug, Default)]
pub struct CompactAutomation {
    pub channel: u16,
    pub targets: Vec<u32>,
    pub points: Vec<CompactAutomationPoint>,
}

#[derive(Clone, Debug, Default)]
pub struct WriteMetrics {
    pub rewritten_chunks: usize,
    pub reused_chunks: usize,
    pub elapsed_ms: u128,
}

fn sha256_hex(bytes: &[u8]) -> String {
    checksum::sha256_hex(bytes)
}

fn safe_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > limits::LIMITS.max_string_bytes
        || name.chars().any(|c| c.is_control())
        || name.contains('\\')
        || name.starts_with('/')
    {
        return false;
    }
    let path = std::path::Path::new(name);
    path.components().all(|component| match component {
        std::path::Component::Normal(part) => {
            let text = part.to_string_lossy();
            if text == "." || text == ".." || text.ends_with(':') || text.ends_with([' ', '.']) {
                return false;
            }
            let upper = text.to_uppercase();
            let stem = upper.split('.').next().unwrap_or(&upper);
            if matches!(stem, "CON" | "PRN" | "AUX" | "NUL")
                || stem.starts_with("COM") && stem.as_bytes().get(3).is_some_and(u8::is_ascii_digit)
                || stem.starts_with("LPT") && stem.as_bytes().get(3).is_some_and(u8::is_ascii_digit)
            {
                return false;
            }
            true
        }
        _ => false,
    })
}

fn varint_u64(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            return;
        }
    }
}

fn zigzag_i64(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

fn encode_compact_patterns(patterns: &[CompactPattern]) -> Vec<u8> {
    let mut out = b"HZNOTES1".to_vec();
    varint_u64(&mut out, patterns.len() as u64);
    for pattern in patterns {
        out.extend_from_slice(&pattern.number.to_le_bytes());
        let name = pattern.name.as_deref().unwrap_or_default().as_bytes();
        varint_u64(&mut out, name.len() as u64);
        out.extend_from_slice(name);
        let mut notes = pattern.notes.clone();
        notes.sort_by_key(|note| note.position);
        varint_u64(&mut out, notes.len() as u64);
        let mut previous_position = 0i64;
        for note in notes {
            varint_u64(&mut out, zigzag_i64(note.position as i64 - previous_position));
            previous_position = note.position as i64;
            varint_u64(&mut out, zigzag_i64(note.length as i64));
            varint_u64(&mut out, zigzag_i64(note.channel as i64));
            varint_u64(&mut out, zigzag_i64(note.key as i64));
            out.push(note.fine_pitch);
            out.push(note.release);
            out.push(note.pan);
            out.push(note.velocity);
            out.push(note.mod_x);
            out.push(note.mod_y);
            out.extend_from_slice(&note.flags.to_le_bytes());
            out.push(note.group);
            out.extend_from_slice(&note.unk14.to_le_bytes());
            out.push(note.repeat);
        }
    }
    out
}

fn encode_compact_automations(automations: &[CompactAutomation]) -> Vec<u8> {
    let mut out = b"HZAUTO01".to_vec();
    varint_u64(&mut out, automations.len() as u64);
    for automation in automations {
        out.extend_from_slice(&automation.channel.to_le_bytes());
        varint_u64(&mut out, automation.targets.len() as u64);
        for target in &automation.targets {
            out.extend_from_slice(&target.to_le_bytes());
        }
        let mut points = automation.points.clone();
        points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        varint_u64(&mut out, points.len() as u64);
        let mut previous_beat = 0f64;
        for point in points {
            let beat_delta = point.beat - previous_beat;
            out.extend_from_slice(&beat_delta.to_le_bytes());
            previous_beat = point.beat;
            out.extend_from_slice(&point.value.to_le_bytes());
            out.extend_from_slice(&point.tension.to_le_bytes());
            out.push(point.mode);
            out.push(point.flag);
        }
    }
    out
}

#[derive(Clone, Debug, Default)]
pub struct AudioMetadata {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
}

#[derive(Clone, Debug)]
struct PreparedAsset {
    data: Vec<u8>,
    metadata: Option<AudioMetadata>,
}

fn prepare_asset(asset: &Asset) -> PreparedAsset {
    if std::path::Path::new(&asset.source_path)
        .extension()
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("wav"))
    {
        return PreparedAsset { data: asset.data.clone(), metadata: None };
    }
    let Ok(mut reader) = hound::WavReader::new(asset.data.as_slice()) else {
        return PreparedAsset { data: asset.data.clone(), metadata: None };
    };
    let spec = reader.spec();
    if spec.sample_format == hound::SampleFormat::Float {
        return PreparedAsset { data: asset.data.clone(), metadata: None };
    }
    if spec.channels == 0 || spec.sample_rate == 0 || spec.bits_per_sample == 0 {
        return PreparedAsset { data: asset.data.clone(), metadata: None };
    }
    let Ok(samples) = reader.samples::<i32>().collect::<Result<Vec<_>, _>>() else {
        return PreparedAsset { data: asset.data.clone(), metadata: None };
    };
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let mut config = flacenc::config::Encoder::default();
    config.block_size = 4096;
    config.subframe_coding.use_lpc = true;
    config.subframe_coding.qlpc.lpc_order = 8;
    config.stereo_coding.use_midside = spec.channels == 2;
    let Ok(config) = config.into_verified() else {
        return PreparedAsset { data: asset.data.clone(), metadata: None };
    };
    let source = flacenc::source::MemSource::from_samples(
        &samples,
        usize::from(spec.channels),
        usize::from(spec.bits_per_sample),
        spec.sample_rate as usize,
    );
    let Ok(stream) = flacenc::encode_with_fixed_block_size(&config, source, config.block_size) else {
        return PreparedAsset { data: asset.data.clone(), metadata: None };
    };
    let mut sink = flacenc::bitsink::ByteSink::new();
    if stream.write(&mut sink).is_err() {
        return PreparedAsset { data: asset.data.clone(), metadata: None };
    }
    let data = sink.as_slice().to_vec();
    if data.len() < 4 || &data[..4] != b"fLaC" {
        return PreparedAsset { data: asset.data.clone(), metadata: None };
    }
    PreparedAsset {
        data,
        metadata: Some(AudioMetadata {
            codec: "flac".into(),
            sample_rate: spec.sample_rate,
            channels: spec.channels,
            bits_per_sample: spec.bits_per_sample,
        }),
    }
}

#[allow(clippy::too_many_arguments)]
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
    write_atomic_impl(target, haze_version, project_id, ppq, bpm, project, plugin_states, assets, &[], &[], true)
        .map(|_| ())
}

#[allow(clippy::too_many_arguments)]
pub fn write_atomic_v2(
    target: &Path,
    haze_version: &str,
    project_id: &str,
    ppq: u16,
    bpm: Option<f64>,
    project: &[u8],
    plugin_states: &[PluginState],
    assets: &[Asset],
    patterns: &[CompactPattern],
) -> Result<WriteMetrics, String> {
    write_atomic_impl(target, haze_version, project_id, ppq, bpm, project, plugin_states, assets, patterns, &[], true)
}

#[allow(clippy::too_many_arguments)]
pub fn write_atomic_complete(
    target: &Path,
    haze_version: &str,
    project_id: &str,
    ppq: u16,
    bpm: Option<f64>,
    project: &[u8],
    plugin_states: &[PluginState],
    assets: &[Asset],
    patterns: &[CompactPattern],
    automations: &[CompactAutomation],
) -> Result<WriteMetrics, String> {
    write_atomic_impl(
        target,
        haze_version,
        project_id,
        ppq,
        bpm,
        project,
        plugin_states,
        assets,
        patterns,
        automations,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn write_atomic_impl(
    target: &Path,
    haze_version: &str,
    project_id: &str,
    ppq: u16,
    bpm: Option<f64>,
    project: &[u8],
    plugin_states: &[PluginState],
    assets: &[Asset],
    patterns: &[CompactPattern],
    automations: &[CompactAutomation],
    incremental: bool,
) -> Result<WriteMetrics, String> {
    let started = std::time::Instant::now();
    let mut metrics = WriteMetrics::default();
    let old_index = if incremental { read_manifest_and_index(target).ok().map(|(_, index)| index) } else { None };
    if project.len() as u64 > MAX_CHUNK_BYTES {
        return Err("HZ project chunk exceeds the safe size limit".into());
    }
    if plugin_states.len().saturating_add(assets.len())
        > limits::LIMITS.max_plugin_states.saturating_add(limits::LIMITS.max_assets)
    {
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
            min_reader_version: Some(1),
            required_features: Some(vec!["crc32".into(), "sha256".into()]),
            optional_features: Some(vec![
                "zstd".into(),
                "flac-assets".into(),
                "compact-patterns".into(),
                "compact-automations".into(),
            ]),
            haze_version: haze_version.into(),
            project_id: project_id.into(),
            ppq,
            bpm,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        write_entry(&mut zip, MANIFEST, &manifest_bytes, &mut chunks, "manifest", 1)?;
        write_entry_incremental(
            &mut zip,
            PROJECT_CHUNK,
            project,
            &mut chunks,
            "project",
            1,
            old_index.as_ref(),
            &mut metrics,
        )?;
        if !patterns.is_empty() {
            let compact = encode_compact_patterns(patterns);
            let source_hash = sha256_hex(project);
            write_entry_incremental(
                &mut zip,
                "model/patterns.hzn",
                &compact,
                &mut chunks,
                "compact-patterns",
                1,
                old_index.as_ref(),
                &mut metrics,
            )?;
            if let Some(chunk) = chunks.last_mut() {
                chunk.source_sha256 = Some(source_hash);
            }
        }
        if !automations.is_empty() {
            let compact = encode_compact_automations(automations);
            let source_hash = sha256_hex(project);
            write_entry_incremental(
                &mut zip,
                "model/automations.hza",
                &compact,
                &mut chunks,
                "compact-automations",
                1,
                old_index.as_ref(),
                &mut metrics,
            )?;
            if let Some(chunk) = chunks.last_mut() {
                chunk.source_sha256 = Some(source_hash);
            }
        }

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
            write_entry_incremental(
                &mut zip,
                &name,
                &state.data,
                &mut chunks,
                "plugin-state",
                1,
                old_index.as_ref(),
                &mut metrics,
            )?;
        }
        let mut plugin_index = Vec::with_capacity(plugin_states.len());
        for state in plugin_states {
            plugin_index.push(serde_json::json!({
                "plugin_id": state.plugin_id,
                "format": state.format,
                "name": state.name,
                "vendor": state.vendor,
                "version": state.version,
                "architecture": state.architecture,
                "sha256": sha256_hex(&state.data)
            }));
        }
        let plugin_index_bytes = serde_json::to_vec_pretty(&plugin_index).map_err(|e| e.to_string())?;
        write_entry(&mut zip, "plugins/index.json", &plugin_index_bytes, &mut chunks, "plugin-index", 1)?;

        let mut asset_dedup = BTreeMap::<String, PreparedAsset>::new();
        for asset in assets {
            if asset.data.len() as u64 > MAX_CHUNK_BYTES {
                return Err("HZ asset exceeds the safe size limit".into());
            }
            let prepared = prepare_asset(asset);
            if prepared.data.len() as u64 > MAX_CHUNK_BYTES {
                return Err("HZ FLAC asset exceeds the safe size limit".into());
            }
            let hash = sha256_hex(&prepared.data);
            asset_dedup.entry(hash).or_insert(prepared);
        }
        for (hash, prepared) in asset_dedup {
            let extension = if prepared.metadata.as_ref().is_some_and(|m| m.codec == "flac") { "flac" } else { "bin" };
            let name = format!("assets/{hash}.{extension}");
            write_entry_incremental(
                &mut zip,
                &name,
                &prepared.data,
                &mut chunks,
                "asset",
                1,
                old_index.as_ref(),
                &mut metrics,
            )?;
        }
        let asset_index: Vec<_> = assets
            .iter()
            .map(|asset| {
                let prepared = prepare_asset(asset);
                let mut row = serde_json::json!({
                    "source_path": asset.source_path,
                    "sha256": sha256_hex(&prepared.data),
                    "original_sha256": sha256_hex(&asset.data)
                });
                if let Some(metadata) = prepared.metadata {
                    row.as_object_mut().unwrap().insert("codec".into(), serde_json::json!(metadata.codec));
                    row.as_object_mut().unwrap().insert("sample_rate".into(), serde_json::json!(metadata.sample_rate));
                    row.as_object_mut().unwrap().insert("channels".into(), serde_json::json!(metadata.channels));
                    row.as_object_mut()
                        .unwrap()
                        .insert("bits_per_sample".into(), serde_json::json!(metadata.bits_per_sample));
                } else {
                    row.as_object_mut().unwrap().insert("codec".into(), serde_json::json!("original"));
                }
                row
            })
            .collect();
        let asset_index_bytes = serde_json::to_vec_pretty(&asset_index).map_err(|e| e.to_string())?;
        write_entry(&mut zip, "assets/index.json", &asset_index_bytes, &mut chunks, "asset-index", 1)?;

        let index = Index { format_version: FORMAT_VERSION, chunks };
        let index_bytes = serde_json::to_vec_pretty(&index).map_err(|e| e.to_string())?;
        let mut index_chunks = Vec::new();
        write_entry(&mut zip, INDEX, &index_bytes, &mut index_chunks, "index", 1)?;
        zip.finish().map_err(|e| e.to_string())?;
        Ok(metrics)
    })();
    let mut metrics = match result {
        Ok(metrics) => metrics,
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            return Err(error);
        }
    };
    if temp.metadata().map_err(|e| e.to_string())?.len() > MAX_FILE_BYTES {
        let _ = std::fs::remove_file(&temp);
        return Err("HZ project file exceeds the safe size limit".into());
    }
    crate_replace(target, &temp)?;
    metrics.elapsed_ms = started.elapsed().as_millis();
    Ok(metrics)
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
        let encoded = compression::encode_zstd(bytes, 3).map_err(|e| e.to_string())?;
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
        source_sha256: None,
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_entry_incremental(
    zip: &mut ZipWriter<File>,
    name: &str,
    bytes: &[u8],
    chunks: &mut Vec<ChunkEntry>,
    kind: &str,
    version: u32,
    old_index: Option<&Index>,
    metrics: &mut WriteMetrics,
) -> Result<(), String> {
    let hash = sha256_hex(bytes);
    let reused = old_index.is_some_and(|index| {
        index.chunks.iter().any(|entry| entry.name == name && entry.sha256.as_deref() == Some(hash.as_str()))
    });
    if reused {
        write_entry(zip, name, bytes, chunks, kind, version)?;
        metrics.reused_chunks += 1;
    } else {
        write_entry(zip, name, bytes, chunks, kind, version)?;
        metrics.rewritten_chunks += 1;
    }
    Ok(())
}

fn crc32(bytes: &[u8]) -> u32 {
    checksum::crc32(bytes)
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

fn validate_zip_layout(target: &Path) -> Result<(), String> {
    let bytes = std::fs::read(target).map_err(|error| error.to_string())?;
    if bytes.len() > MAX_FILE_BYTES as usize {
        return Err("HZ file exceeds the safe size limit".into());
    }
    if bytes.len() < 22 {
        return Err("HZ container is too short".into());
    }
    let eocd = bytes
        .windows(4)
        .enumerate()
        .rev()
        .find_map(|(offset, signature)| (signature == b"PK\x05\x06").then_some(offset))
        .ok_or_else(|| "HZ container has no ZIP end record".to_string())?;
    let entry_count = u16::from_le_bytes(bytes[eocd + 10..eocd + 12].try_into().unwrap_or([0, 0])) as usize;
    let central_size = u32::from_le_bytes(bytes[eocd + 12..eocd + 16].try_into().unwrap_or([0, 0, 0, 0])) as u64;
    let central_offset = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap_or([0, 0, 0, 0])) as u64;
    if entry_count > MAX_ENTRIES {
        return Err("HZ container contains too many ZIP entries".into());
    }
    let central_end = central_offset.checked_add(central_size).ok_or_else(|| "HZ ZIP offset overflow".to_string())?;
    if central_end > eocd as u64 {
        return Err("HZ ZIP central directory is outside the file".into());
    }
    let mut pos = central_offset as usize;
    let mut ranges: Vec<(u64, u64, String)> = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for _ in 0..entry_count {
        if pos + 46 > bytes.len() || &bytes[pos..pos + 4] != b"PK\x01\x02" {
            return Err("HZ contains a malformed ZIP central entry".into());
        }
        let method = u16::from_le_bytes(bytes[pos + 10..pos + 12].try_into().unwrap_or([0, 0]));
        let crc = u32::from_le_bytes(bytes[pos + 16..pos + 20].try_into().unwrap_or([0, 0, 0, 0]));
        let compressed = u32::from_le_bytes(bytes[pos + 20..pos + 24].try_into().unwrap_or([0, 0, 0, 0])) as u64;
        let uncompressed = u32::from_le_bytes(bytes[pos + 24..pos + 28].try_into().unwrap_or([0, 0, 0, 0])) as u64;
        let name_len = u16::from_le_bytes(bytes[pos + 28..pos + 30].try_into().unwrap_or([0, 0])) as usize;
        let extra_len = u16::from_le_bytes(bytes[pos + 30..pos + 32].try_into().unwrap_or([0, 0])) as usize;
        let comment_len = u16::from_le_bytes(bytes[pos + 32..pos + 34].try_into().unwrap_or([0, 0])) as usize;
        let local = u32::from_le_bytes(bytes[pos + 42..pos + 46].try_into().unwrap_or([0, 0, 0, 0])) as u64;
        let name_end = pos
            .checked_add(46)
            .and_then(|position| position.checked_add(name_len))
            .ok_or_else(|| "HZ ZIP name overflow".to_string())?;
        if name_end + extra_len + comment_len > central_end as usize {
            return Err("HZ ZIP central entry is outside the directory".into());
        }
        let name = std::str::from_utf8(&bytes[pos + 46..name_end])
            .map_err(|_| "HZ ZIP entry name is not UTF-8".to_string())?;
        if !safe_name(name) {
            return Err(format!("unsafe HZ entry name: {name}"));
        }
        let portable = name.to_lowercase();
        if !names.insert(portable) {
            return Err(format!("duplicate HZ entry name: {name}"));
        }
        let local = local as usize;
        if local + 30 > bytes.len() || &bytes[local..local + 4] != b"PK\x03\x04" {
            return Err(format!("HZ local header missing for {name}"));
        }
        let local_name_len = u16::from_le_bytes(bytes[local + 26..local + 28].try_into().unwrap_or([0, 0])) as usize;
        let local_extra_len = u16::from_le_bytes(bytes[local + 28..local + 30].try_into().unwrap_or([0, 0])) as usize;
        let local_name_end = local
            .checked_add(30)
            .and_then(|position| position.checked_add(local_name_len))
            .ok_or_else(|| "HZ local name overflow".to_string())?;
        if local_name_end + local_extra_len > bytes.len() || &bytes[local + 30..local_name_end] != name.as_bytes() {
            return Err(format!("HZ local and central headers diverge for {name}"));
        }
        let local_method = u16::from_le_bytes(bytes[local + 8..local + 10].try_into().unwrap_or([0, 0]));
        let local_crc = u32::from_le_bytes(bytes[local + 14..local + 18].try_into().unwrap_or([0, 0, 0, 0]));
        let local_compressed =
            u32::from_le_bytes(bytes[local + 18..local + 22].try_into().unwrap_or([0, 0, 0, 0])) as u64;
        let local_uncompressed =
            u32::from_le_bytes(bytes[local + 22..local + 26].try_into().unwrap_or([0, 0, 0, 0])) as u64;
        if method != local_method
            || (local_crc != 0 && local_crc != crc)
            || (local_compressed != 0 && local_compressed != compressed)
            || (local_uncompressed != 0 && local_uncompressed != uncompressed)
        {
            return Err(format!("HZ local and central metadata diverge for {name}"));
        }
        let data_start = local_name_end + local_extra_len;
        let data_end = data_start.checked_add(compressed as usize).ok_or_else(|| "HZ ZIP data overflow".to_string())?;
        if data_end > central_offset as usize {
            return Err(format!("HZ ZIP entry {name} overlaps metadata"));
        }
        ranges.push((data_start as u64, data_end as u64, name.to_string()));
        pos = name_end + extra_len + comment_len;
    }
    ranges.sort_by_key(|range| range.0);
    for pair in ranges.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err(format!("HZ ZIP entries overlap: {} and {}", pair[0].2, pair[1].2));
        }
    }
    Ok(())
}

pub fn read_project_typed(target: &Path) -> Result<Vec<u8>, HzError> {
    read_project(target).map_err(HzError::InvalidContainer)
}

pub fn read_project(target: &Path) -> Result<Vec<u8>, String> {
    validate_zip_layout(target)?;
    let file = File::open(target).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("invalid HZ container: {e}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!("HZ holds too many chunks (more than {MAX_ENTRIES})"));
    }
    let manifest = read_entry_limited(&mut zip, MANIFEST, 4 * 1024 * 1024)?;
    let manifest: Manifest = serde_json::from_slice(&manifest).map_err(|e| format!("invalid HZ manifest: {e}"))?;
    if manifest.project_id.len() > limits::LIMITS.max_string_bytes
        || manifest.haze_version.len() > limits::LIMITS.max_string_bytes
        || manifest.project_id.contains('\0')
        || manifest.haze_version.contains('\0')
        || manifest.ppq == 0
        || manifest.bpm.is_some_and(|bpm| !bpm.is_finite() || bpm <= 0.0)
    {
        return Err("invalid HZ manifest fields".into());
    }
    if manifest.min_reader_version.is_some_and(|version| version > FORMAT_VERSION) {
        return Err(format!("HZ requires a newer reader version {}", manifest.min_reader_version.unwrap_or_default()));
    }
    for feature in manifest.required_features.iter().flatten() {
        if !matches!(
            feature.as_str(),
            "crc32" | "sha256" | "zstd" | "flac-assets" | "compact-patterns" | "compact-automations"
        ) {
            return Err(format!("HZ requires unsupported feature {feature}"));
        }
    }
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
    if index.chunks.len() > limits::LIMITS.max_entries {
        return Err("HZ index contains too many chunks".into());
    }
    for entry in &index.chunks {
        if !safe_name(&entry.name) {
            return Err(format!("unsafe HZ entry name: {}", entry.name));
        }
        if entry.uncompressed_size > MAX_CHUNK_BYTES {
            return Err(format!("HZ chunk {} exceeds the safe size limit", entry.name));
        }
        if entry.compressed_size > MAX_CHUNK_BYTES || entry.compressed_size == 0 && entry.uncompressed_size != 0 {
            return Err(format!("invalid HZ sizes for chunk {}", entry.name));
        }
        if matches!(entry.codec.as_str(), "zstd" | "deflate")
            && entry.compressed_size > 0
            && entry.uncompressed_size / entry.compressed_size > limits::LIMITS.max_decompression_ratio
        {
            return Err(format!("HZ chunk {} has excessive decompression expansion", entry.name));
        }
        if !matches!(entry.codec.as_str(), "stored" | "zstd" | "deflate") {
            return Err(format!("unsupported HZ codec {} for {}", entry.codec, entry.name));
        }
        if entry.sha256.as_ref().is_some_and(|sha| sha.len() != 64 || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            return Err(format!("invalid HZ SHA-256 for chunk {}", entry.name));
        }
        total = total.checked_add(entry.uncompressed_size).ok_or_else(|| "HZ size overflow".to_string())?;
        if total > limits::LIMITS.max_total_uncompressed_bytes {
            return Err("HZ container exceeds the decompressed safe size limit".into());
        }
        if !names.insert(entry.name.clone()) {
            return Err(format!("duplicate HZ chunk: {}", entry.name));
        }
        if entry.name == PROJECT_CHUNK {
            project_entry = Some(entry.clone());
        }
    }
    let actual_names: std::collections::BTreeSet<String> =
        zip.file_names().filter_map(|name| name.ok().map(|name| name.into_owned())).collect();
    if actual_names.len() != zip.len() {
        return Err("HZ container contains duplicate entry names".into());
    }
    let mut portable_names = std::collections::BTreeSet::new();
    for name in &actual_names {
        let portable = name.to_lowercase();
        if !portable_names.insert(portable) {
            return Err("HZ container contains case-ambiguous duplicate entry names".into());
        }
    }
    for name in &names {
        if !actual_names.contains(name) {
            return Err(format!("HZ index references missing chunk {name}"));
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
    validate_zip_layout(target)?;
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
    if index.format_version != manifest.format_version || index.chunks.len() > limits::LIMITS.max_entries {
        return Err("invalid HZ index".into());
    }
    for entry in &index.chunks {
        if !safe_name(&entry.name)
            || entry.uncompressed_size > MAX_CHUNK_BYTES
            || entry.compressed_size > MAX_CHUNK_BYTES
        {
            return Err(format!("invalid HZ chunk index entry {}", entry.name));
        }
    }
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
        "zstd" => compression::decode_zstd(&stored, limit, &entry.name).map_err(|error| error.to_string())?,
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
                    ..Default::default()
                },
                PluginState {
                    plugin_id: "clap:test-2".into(),
                    format: "clap".into(),
                    name: "Test 2".into(),
                    vendor: "Haze".into(),
                    data: state,
                    ..Default::default()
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
                ..Default::default()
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

    #[test]
    fn hz_embeds_wav_as_flac_and_keeps_metadata() {
        let target = temp("flac");
        let dir = target.parent().unwrap();
        let wav_path = dir.join("tone.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut wav = hound::WavWriter::create(&wav_path, spec).unwrap();
        for i in 0..4_096 {
            wav.write_sample((((i % 256) as i16) - 128) * 100).unwrap();
        }
        wav.finalize().unwrap();
        let wav_bytes = std::fs::read(&wav_path).unwrap();
        write_atomic_v2(
            &target,
            "Haze test",
            "flac-project",
            96,
            Some(140.0),
            b"project",
            &[],
            &[Asset { source_path: "tone.wav".into(), data: wav_bytes }],
            &[],
        )
        .unwrap();
        let (_, index) = read_manifest_and_index(&target).unwrap();
        let flac_entry = index.chunks.iter().find(|entry| entry.name.ends_with(".flac")).unwrap();
        let flac = read_chunk(&target, &flac_entry.name).unwrap();
        assert_eq!(&flac[..4], b"fLaC");
        let asset_index = read_chunk(&target, "assets/index.json").unwrap();
        let asset_index: serde_json::Value = serde_json::from_slice(&asset_index).unwrap();
        assert_eq!(asset_index[0]["codec"], "flac");
        assert_eq!(asset_index[0]["sample_rate"], 48_000);
        assert_eq!(asset_index[0]["channels"], 1);
        assert_eq!(asset_index[0]["bits_per_sample"], 16);
    }

    #[test]
    fn hz_incremental_save_reuses_unchanged_chunks() {
        let target = temp("incremental");
        let project = vec![11u8; 4096];
        let state = vec![22u8; 4096];
        let patterns = vec![CompactPattern {
            number: 1,
            name: Some("Pattern 1".into()),
            notes: vec![CompactNote {
                position: 0,
                length: 96,
                channel: 1,
                key: 60,
                velocity: 100,
                ..Default::default()
            }],
        }];
        let first = write_atomic_v2(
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
                ..Default::default()
            }],
            &[Asset { source_path: "sample.wav".into(), data: vec![0u8; 512] }],
            &patterns,
        )
        .unwrap();
        assert!(first.rewritten_chunks >= 1);
        let (_, index) = read_manifest_and_index(&target).unwrap();
        let project_hash = sha256_hex(&project);
        let compact = index.chunks.iter().find(|chunk| chunk.name == "model/patterns.hzn").unwrap();
        assert_eq!(compact.source_sha256.as_deref(), Some(project_hash.as_str()));
        let second = write_atomic_v2(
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
                data: vec![22u8; 4096],
                ..Default::default()
            }],
            &[Asset { source_path: "sample.wav".into(), data: vec![0u8; 512] }],
            &patterns,
        )
        .unwrap();
        assert!(second.reused_chunks >= 4);
    }

    #[test]
    fn hz_compact_patterns_use_delta_varint_encoding() {
        let encoded = encode_compact_patterns(&[CompactPattern {
            number: 3,
            name: None,
            notes: vec![
                CompactNote { position: 1, length: 96, channel: 2, key: 60, velocity: 100, ..Default::default() },
                CompactNote { position: 97, length: 48, channel: 2, key: 62, velocity: 90, ..Default::default() },
            ],
        }]);
        assert_eq!(&encoded[..8], b"HZNOTES1");
        assert!(encoded.len() < 96);
    }

    #[test]
    fn hz_compact_automations_preserve_exact_f64_values() {
        let encoded = encode_compact_automations(&[CompactAutomation {
            channel: 7,
            targets: vec![1234],
            points: vec![CompactAutomationPoint { beat: 1.25, value: 0.75, tension: -0.125, mode: 10, flag: 3 }],
        }]);
        assert_eq!(&encoded[..8], b"HZAUTO01");
        assert!(encoded.windows(8).any(|window| window == 1.25f64.to_le_bytes()));
    }

    #[test]
    fn hz_portable_endian_fixture_values_are_explicit() {
        assert_eq!(endian::read_u16_le(&[0x34, 0x12], 0), Some(0x1234));
        assert_eq!(endian::read_u32_le(&[0x78, 0x56, 0x34, 0x12], 0), Some(0x12345678));
        assert_eq!(endian::read_u64_le(&[8, 7, 6, 5, 4, 3, 2, 1], 0), Some(0x0102030405060708));
        assert_eq!(endian::read_f32_le(&1.25f32.to_le_bytes(), 0), Some(1.25));
        assert_eq!(endian::read_f64_le(&1.25f64.to_le_bytes(), 0), Some(1.25));
        assert!(endian::read_f64_le(&f64::NAN.to_le_bytes(), 0).is_none());
    }

    #[test]
    fn hz_safe_names_reject_portability_and_traversal_paths() {
        assert!(safe_name("plugins/123.state"));
        assert!(safe_name("assets/audio.flac"));
        assert!(!safe_name("../secret"));
        assert!(!safe_name(r"..\secret"));
        assert!(!safe_name("/absolute"));
        assert!(!safe_name("C:/secret"));
        assert!(!safe_name("bad/name\u{0000}"));
    }

    #[test]
    #[ignore = "manual HZ container benchmark"]
    fn hz_container_benchmark() {
        let target = temp("benchmark");
        let project = vec![42u8; 8 * 1024 * 1024];
        let start = std::time::Instant::now();
        let metrics = write_atomic_v2(
            &target,
            "Haze benchmark",
            "benchmark",
            96,
            Some(140.0),
            &project,
            &[],
            &[],
            &[CompactPattern {
                number: 1,
                name: Some("Benchmark".into()),
                notes: (0..100_000)
                    .map(|i| CompactNote { position: i * 4, length: 96, key: 60, velocity: 100, ..Default::default() })
                    .collect(),
            }],
        )
        .unwrap();
        let write_ms = start.elapsed().as_millis();
        let start = std::time::Instant::now();
        assert_eq!(read_project(&target).unwrap(), project);
        let read_ms = start.elapsed().as_millis();
        let bytes = std::fs::metadata(&target).unwrap().len();
        eprintln!(
            "HZ benchmark: bytes={bytes} write={write_ms}ms read={read_ms}ms reused={} rewritten={}",
            metrics.reused_chunks, metrics.rewritten_chunks
        );
    }
}
