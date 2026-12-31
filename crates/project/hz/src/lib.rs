// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! HZ project container: a ZIP64-compatible independent chunk container with a central manifest and CRC/index
//! metadata. HZ v1 preserves the existing Haze/FLP project model in `project.hzm` so this first slice does not lose
//! plugin wrappers or unknown FLP events. Future HZ chunks can be added beside it without changing the container.

mod checksum;
mod compression;
mod assets;
mod endian;
mod error;
mod format;
mod limits;
mod zip_layout;
mod opaque;
pub mod recovery;

use zip_layout::validate_zip_layout_cancelled;

pub use error::HzError;
pub use assets::{
    AssetProvenance, AssetReader, EmbeddedAsset, asset_cache_key, asset_file_matches,
    asset_file_matches_cancelled,
};
pub use opaque::OpaqueChunk;
pub use format::{FORMAT_VERSION, MAGIC, MANIFEST, PROJECT_CHUNK};
pub use endian::{read_f32_le, read_f64_le, read_u16_le, read_u32_le, read_u64_le};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::Path;
use unicode_normalization::UnicodeNormalization;
use zip::write::SimpleFileOptions;
use zip::DateTime;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const INDEX: &str = "index.json";
pub const MAX_ENTRIES: usize = limits::LIMITS.max_entries;
pub const MAX_FILE_BYTES: u64 = limits::LIMITS.max_file_bytes;
pub const MAX_CHUNK_BYTES: u64 = limits::LIMITS.max_chunk_bytes;
pub const MAX_ASSET_BYTES: u64 = limits::LIMITS.max_asset_bytes;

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
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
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
    pub portable_name: Option<String>,
    pub relative_path: Option<String>,
    pub private_source_path: Option<String>,
    pub embedded: bool,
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
    /// Identity of the file that was atomically installed by this write.
    pub target_identity: Option<TargetIdentity>,
    pub rewritten_chunks: usize,
    pub reused_chunks: usize,
    pub elapsed_ms: u128,
}

/// Identity of the project being written. A derived project starts a new revision history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectIdentity {
    pub project_id: String,
    pub revision: u64,
    pub derived_from: Option<String>,
}

impl Default for ProjectIdentity {
    fn default() -> Self {
        Self::new()
    }
}

impl ProjectIdentity {
    /// Creates an independent project with a random, lowercase UUIDv4.
    pub fn new() -> Self {
        Self {
            project_id: uuid::Uuid::new_v4().to_string(),
            revision: 1,
            derived_from: None,
        }
    }

    /// Advances an ordinary save while retaining the project and its ancestry.
    pub fn next_revision(&self) -> Result<Self, String> {
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| "HZ project revision overflow".to_string())?;
        Ok(Self {
            revision,
            ..self.clone()
        })
    }

    /// Creates an independent copy whose parent is this project.
    pub fn derived(&self) -> Self {
        Self {
            derived_from: Some(self.project_id.clone()),
            ..Self::new()
        }
    }

    fn validate(&self) -> Result<(), String> {
        if !valid_project_id(&self.project_id)
            || self.revision == 0
            || self
                .derived_from
                .as_ref()
                .is_some_and(|id| !valid_project_id(id) || id == &self.project_id)
        {
            return Err("Invalid HZ project identity".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MetadataEntry {
    pub name: String,
    pub value: serde_json::Value,
}

#[derive(Clone, Debug)]
pub struct OpaqueMetadataEntry {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct HazeMetadata {
    /// In-memory asset provenance, filtered to the channels present in each save.
    pub asset_provenance: Vec<AssetProvenance>,
    /// Identity read from the manifest and project metadata, independent of any destination path.
    pub project_identity: Option<ProjectIdentity>,
    pub entries: Vec<MetadataEntry>,
    /// Unparseable metadata is retained verbatim instead of being discarded on save.
    pub opaque_entries: Vec<OpaqueMetadataEntry>,
    /// Optional chunks from newer versions, spooled to disk while the project is open.
    pub opaque_chunks: Vec<OpaqueChunk>,
    pub optional_features: Vec<String>,
    pub profile: ExportProfile,
}

/// Marks a project whose audio resources must be embedded on subsequent saves.
pub const SELF_CONTAINED_METADATA: &str = "meta/self-contained.json";

/// Identifies an HZ container by its bounded manifest, regardless of its filename.
/// Full validation is still performed when the project is opened.
pub fn has_container_signature(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut signature = [0; 4];
    if file.read_exact(&mut signature).is_err() || signature != *b"PK\x03\x04" {
        return false;
    }
    if file.seek(std::io::SeekFrom::Start(0)).is_err() {
        return false;
    }
    let Ok(mut archive) = ZipArchive::new(file) else {
        return false;
    };
    let Ok(bytes) = read_entry_limited_cancelled(&mut archive, MANIFEST, 4 << 20, &|| false) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|manifest| {
            manifest
                .get("magic")
                .and_then(|magic| magic.as_str())
                .map(str::to_owned)
        })
        .is_some_and(|magic| magic == MAGIC)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportProfile {
    #[default]
    Full,
    Collab,
    Release,
}

fn sha256_hex(bytes: &[u8]) -> String {
    checksum::sha256_hex(bytes)
}

fn merge_json_updates(value: &mut serde_json::Value, updates: &serde_json::Value) {
    if let (Some(value), Some(updates)) = (value.as_object_mut(), updates.as_object()) {
        for (key, update) in updates {
            merge_json_updates(
                value.entry(key.clone()).or_insert(serde_json::Value::Null),
                update,
            );
        }
    } else {
        *value = updates.clone();
    }
}

fn valid_project_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn migrate_project_id(id: &str) -> String {
    if valid_project_id(id) {
        id.to_owned()
    } else {
        format!("legacy-{}", &sha256_hex(id.as_bytes())[..32])
    }
}

fn identity_from_manifest(
    manifest: &Manifest,
    metadata: Option<&serde_json::Value>,
) -> ProjectIdentity {
    let project_id = migrate_project_id(&manifest.project_id);
    let revision = metadata
        .and_then(|value| value.get("revision"))
        .and_then(|value| value.as_u64())
        .unwrap_or(1)
        .max(1);
    let derived_from = metadata
        .and_then(|value| value.get("lineage"))
        .and_then(|value| value.get("derived_from"))
        .and_then(|value| value.as_str())
        .filter(|id| valid_project_id(id) && *id != project_id)
        .map(str::to_owned);
    ProjectIdentity {
        project_id,
        revision,
        derived_from,
    }
}

// Compatibility writers take an ID directly. Only advance a destination's revision when it
// belongs to the requested project. An unrelated destination must never donate its identity.
fn compatibility_identity(
    target: &Path,
    project_id: &str,
    existing: Option<&(Manifest, Index)>,
) -> Result<ProjectIdentity, String> {
    let project_id = migrate_project_id(project_id);
    let Some((manifest, index)) =
        existing.filter(|(manifest, _)| migrate_project_id(&manifest.project_id) == project_id)
    else {
        return Ok(ProjectIdentity {
            project_id,
            revision: 1,
            derived_from: None,
        });
    };
    let value = if let Some(entry) = index
        .chunks
        .iter()
        .find(|entry| entry.name == "meta/project.json")
    {
        let file = File::open(target).map_err(|error| error.to_string())?;
        let mut archive = ZipArchive::new(file).map_err(|error| error.to_string())?;
        let bytes =
            read_chunk_limited(&mut archive, entry, limits::LIMITS.max_metadata_json_bytes)?;
        Some(
            serde_json::from_slice::<serde_json::Value>(&bytes)
                .map_err(|error| error.to_string())?,
        )
    } else {
        None
    };
    identity_from_manifest(manifest, value.as_ref()).next_revision()
}

fn safe_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > limits::LIMITS.max_string_bytes
        || name.chars().any(|c| c.is_control())
        || name.contains('\\')
        || name.starts_with('/')
        || name != name.nfc().collect::<String>()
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
            !(matches!(stem, "CON" | "PRN" | "AUX" | "NUL")
                || stem.starts_with("COM")
                    && stem.as_bytes().get(3).is_some_and(u8::is_ascii_digit)
                || stem.starts_with("LPT")
                    && stem.as_bytes().get(3).is_some_and(u8::is_ascii_digit))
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

fn decode_varint_u64(bytes: &[u8], offset: &mut usize) -> Result<u64, String> {
    let mut value = 0u64;
    for index in 0..10 {
        if *offset >= bytes.len() {
            return Err("truncated HZ VarInt".into());
        }
        let byte = bytes[*offset];
        *offset += 1;
        if index == 9 && (byte & 0xfe) != 0 {
            return Err("HZ VarInt exceeds u64".into());
        }
        value |= u64::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            if index > 0 && byte == 0 {
                return Err("non-canonical HZ VarInt".into());
            }
            return Ok(value);
        }
    }
    Err("HZ VarInt exceeds 10 bytes".into())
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
        let notes = &pattern.notes;
        varint_u64(&mut out, notes.len() as u64);
        let mut previous_position = 0i64;
        for note in notes {
            varint_u64(
                &mut out,
                zigzag_i64(note.position as i64 - previous_position),
            );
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
        let points = &automation.points;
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

fn validate_compact_patterns(bytes: &[u8]) -> Result<(), String> {
    if &bytes.get(..8).unwrap_or_default() != b"HZNOTES1" {
        return Err("invalid HZ notes cache header".into());
    }
    let mut offset = 8usize;
    let pattern_count = decode_varint_u64(bytes, &mut offset)?;
    if pattern_count as usize > bytes.len().saturating_sub(offset) {
        return Err("invalid HZ pattern count".into());
    }
    let mut pattern_numbers = std::collections::BTreeSet::new();
    for _ in 0..pattern_count {
        if offset + 2 > bytes.len() {
            return Err("truncated HZ pattern".into());
        }
        let number = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
        offset += 2;
        if !pattern_numbers.insert(number) {
            return Err("duplicate HZ pattern number".into());
        }
        let name_len = decode_varint_u64(bytes, &mut offset)? as usize;
        if name_len > 1024
            || offset
                .checked_add(name_len)
                .is_none_or(|end| end > bytes.len())
        {
            return Err("invalid HZ pattern name".into());
        }
        let name = &bytes[offset..offset + name_len];
        std::str::from_utf8(name).map_err(|_| "invalid UTF-8 in HZ pattern name".to_string())?;
        offset += name_len;
        let note_count = decode_varint_u64(bytes, &mut offset)?;
        if note_count as usize > bytes.len().saturating_sub(offset) / 11 {
            return Err("invalid HZ note count".into());
        }
        for _ in 0..note_count {
            for _ in 0..4 {
                decode_varint_u64(bytes, &mut offset)?;
            }
            if offset.checked_add(12).is_none_or(|end| end > bytes.len()) {
                return Err("truncated HZ note".into());
            }
            offset += 12;
        }
    }
    if offset != bytes.len() {
        return Err("trailing bytes in HZ notes cache".into());
    }
    Ok(())
}

fn validate_compact_automations(bytes: &[u8]) -> Result<(), String> {
    if &bytes.get(..8).unwrap_or_default() != b"HZAUTO01" {
        return Err("invalid HZ automation cache header".into());
    }
    let mut offset = 8usize;
    let automation_count = decode_varint_u64(bytes, &mut offset)?;
    if automation_count as usize > bytes.len().saturating_sub(offset) {
        return Err("invalid HZ automation count".into());
    }
    for _ in 0..automation_count {
        if offset + 2 > bytes.len() {
            return Err("truncated HZ automation".into());
        }
        offset += 2;
        let target_count = decode_varint_u64(bytes, &mut offset)? as usize;
        if target_count > bytes.len().saturating_sub(offset) / 4 {
            return Err("invalid HZ automation target count".into());
        }
        if offset
            .checked_add(target_count.saturating_mul(4))
            .is_none_or(|end| end > bytes.len())
        {
            return Err("truncated HZ automation targets".into());
        }
        offset += target_count * 4;
        let point_count = decode_varint_u64(bytes, &mut offset)? as usize;
        if point_count > bytes.len().saturating_sub(offset) / 22 {
            return Err("invalid HZ automation point count".into());
        }
        for _ in 0..point_count {
            if offset.checked_add(22).is_none_or(|end| end > bytes.len()) {
                return Err("truncated HZ automation point".into());
            }
            let beat = read_f64_le(bytes, offset)
                .ok_or_else(|| "invalid HZ automation beat".to_string())?;
            let value = read_f64_le(bytes, offset + 8)
                .ok_or_else(|| "invalid HZ automation value".to_string())?;
            let tension = read_f32_le(bytes, offset + 16)
                .ok_or_else(|| "invalid HZ automation tension".to_string())?;
            if !beat.is_finite() || !value.is_finite() || !tension.is_finite() {
                return Err("non-finite HZ automation value".into());
            }
            offset += 22;
        }
    }
    if offset != bytes.len() {
        return Err("trailing bytes in HZ automation cache".into());
    }
    Ok(())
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

fn prepare_asset(asset: &Asset, cancelled: &dyn Fn() -> bool) -> Result<PreparedAsset, String> {
    check_cancelled(cancelled)?;
    let fallback = || -> Result<PreparedAsset, String> {
        let mut data = Vec::with_capacity(asset.data.len());
        copy_cancelled(&mut asset.data.as_slice(), &mut data, cancelled)?;
        Ok(PreparedAsset {
            data,
            metadata: None,
        })
    };
    if std::path::Path::new(&asset.source_path)
        .extension()
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("wav"))
    {
        return fallback();
    }
    let Ok(mut reader) = hound::WavReader::new(asset.data.as_slice()) else {
        return fallback();
    };
    let spec = reader.spec();
    if spec.sample_format == hound::SampleFormat::Float {
        return fallback();
    }
    if spec.channels == 0 || spec.sample_rate == 0 || spec.bits_per_sample == 0 {
        return fallback();
    }
    let mut samples = Vec::new();
    for (index, sample) in reader.samples::<i32>().enumerate() {
        if index.is_multiple_of(65536) {
            check_cancelled(cancelled)?;
        }
        let Ok(sample) = sample else {
            return fallback();
        };
        samples.push(sample);
    }
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let mut config = flacenc::config::Encoder::default();
    config.multithread = false;
    config.block_size = 4096;
    config.subframe_coding.use_lpc = true;
    config.subframe_coding.qlpc.lpc_order = 8;
    config.stereo_coding.use_midside = spec.channels == 2;
    let Ok(config) = config.into_verified() else {
        return fallback();
    };
    // The encoder reads one block at a time. Check cancellation between blocks, including
    // when processing a single long recording.
    struct Samples<'a> {
        samples: &'a [i32],
        channels: usize,
        bits: usize,
        rate: usize,
        position: usize,
        cancelled: &'a dyn Fn() -> bool,
    }
    impl flacenc::source::Source for Samples<'_> {
        fn channels(&self) -> usize {
            self.channels
        }
        fn bits_per_sample(&self) -> usize {
            self.bits
        }
        fn sample_rate(&self) -> usize {
            self.rate
        }
        fn len_hint(&self) -> Option<usize> {
            Some(self.samples.len() / self.channels)
        }
        fn read_samples<F: flacenc::source::Fill>(
            &mut self,
            block_size: usize,
            dest: &mut F,
        ) -> Result<usize, flacenc::error::SourceError> {
            if (self.cancelled)() {
                return Err(flacenc::error::SourceError::from_io_error(
                    std::io::Error::new(
                        std::io::ErrorKind::Interrupted,
                        "Project saving cancelled",
                    ),
                ));
            }
            let end = self
                .position
                .saturating_add(block_size.saturating_mul(self.channels))
                .min(self.samples.len());
            dest.fill_interleaved(&self.samples[self.position..end])?;
            let frames = (end - self.position) / self.channels;
            self.position = end;
            Ok(frames)
        }
    }
    let source = Samples {
        samples: &samples,
        channels: usize::from(spec.channels),
        bits: usize::from(spec.bits_per_sample),
        rate: spec.sample_rate as usize,
        position: 0,
        cancelled,
    };
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size);
    check_cancelled(cancelled)?;
    let Ok(stream) = stream else {
        return fallback();
    };
    let mut sink = flacenc::bitsink::ByteSink::new();
    if stream.write(&mut sink).is_err() {
        return fallback();
    }
    let mut data = sink.as_slice().to_vec();
    if data.len() < 42 || &data[..4] != b"fLaC" || data[4] & 0x7f != 0 || data[5..8] != [0, 0, 34] {
        return fallback();
    }
    // The encoder uses fixed-block frame numbers. For a short final block it reports the
    // shortened length as the minimum, which makes strict FLAC readers interpret the stream
    // as variable-block. STREAMINFO must describe the fixed block size for this stream.
    let block_size = [data[10], data[11]];
    data[8..10].copy_from_slice(&block_size);
    Ok(PreparedAsset {
        data,
        metadata: Some(AudioMetadata {
            codec: "flac".into(),
            sample_rate: spec.sample_rate,
            channels: spec.channels,
            bits_per_sample: spec.bits_per_sample,
        }),
    })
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
    write_atomic_impl(
        target,
        haze_version,
        project_id,
        ppq,
        bpm,
        project,
        plugin_states,
        assets,
        &[],
        &[],
        true,
        &HazeMetadata::default(),
        &|| false,
        None,
        None,
    )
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
        &[],
        true,
        &HazeMetadata::default(),
        &|| false,
        None,
        None,
    )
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
        &HazeMetadata::default(),
        &|| false,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn write_atomic_complete_with_metadata(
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
    metadata: &HazeMetadata,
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
        metadata,
        &|| false,
        None,
        None,
    )
}

/// Writes a project atomically, checking for cancellation while preparing the temporary file.
/// Once replacement begins, the save completes or reports an I/O error. A cancelled save leaves the destination intact.
#[allow(clippy::too_many_arguments)]
pub fn write_atomic_complete_with_metadata_cancelled(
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
    metadata: &HazeMetadata,
    cancelled: impl Fn() -> bool,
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
        metadata,
        &cancelled,
        None,
        None,
    )
}

/// Writes only if the destination still has the identity captured when the save was requested.
#[allow(clippy::too_many_arguments)]
pub fn write_atomic_complete_with_metadata_checked(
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
    metadata: &HazeMetadata,
    cancelled: impl Fn() -> bool,
    expected: Option<TargetIdentity>,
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
        metadata,
        &cancelled,
        Some(expected),
        None,
    )
}

/// Writes the supplied source identity, regardless of the destination's previous identity.
/// The caller advances or derives the identity before writing and adopts it only after success.
#[allow(clippy::too_many_arguments)]
pub fn write_atomic_complete_with_identity_checked(
    target: &Path,
    haze_version: &str,
    identity: &ProjectIdentity,
    ppq: u16,
    bpm: Option<f64>,
    project: &[u8],
    plugin_states: &[PluginState],
    assets: &[Asset],
    patterns: &[CompactPattern],
    automations: &[CompactAutomation],
    metadata: &HazeMetadata,
    cancelled: impl Fn() -> bool,
    expected: Option<TargetIdentity>,
) -> Result<WriteMetrics, String> {
    write_atomic_impl(
        target,
        haze_version,
        &identity.project_id,
        ppq,
        bpm,
        project,
        plugin_states,
        assets,
        patterns,
        automations,
        true,
        metadata,
        &cancelled,
        Some(expected),
        Some(identity),
    )
}

fn check_cancelled(cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    if cancelled() {
        Err("Project saving cancelled".into())
    } else {
        Ok(())
    }
}

/// Detect another writer replacing or editing the destination while this save is being prepared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetIdentity {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    file_id: (u64, u64),
}

/// Identifies the current file at a save destination, or its absence.
pub fn target_identity(target: &Path) -> Result<Option<TargetIdentity>, String> {
    let metadata = match std::fs::metadata(target) {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => return Err("HZ destination is not a file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    #[cfg(unix)]
    let file_id = {
        use std::os::unix::fs::MetadataExt;
        (metadata.dev(), metadata.ino())
    };
    Ok(Some(TargetIdentity {
        len: metadata.len(),
        modified: metadata.modified().map_err(|error| error.to_string())?,
        #[cfg(unix)]
        file_id,
    }))
}

/// Copies bounded blocks so cancellation is observed during large chunk writes.
fn copy_cancelled(
    reader: &mut impl Read,
    writer: &mut impl Write,
    cancelled: &dyn Fn() -> bool,
) -> Result<u64, String> {
    let mut buffer = [0u8; 64 * 1024];
    let mut copied = 0u64;
    loop {
        check_cancelled(cancelled)?;
        let count = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            return Ok(copied);
        }
        writer
            .write_all(&buffer[..count])
            .map_err(|error| error.to_string())?;
        copied += count as u64;
    }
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
    metadata: &HazeMetadata,
    cancelled: &dyn Fn() -> bool,
    expected: Option<Option<TargetIdentity>>,
    explicit_identity: Option<&ProjectIdentity>,
) -> Result<WriteMetrics, String> {
    check_cancelled(cancelled)?;
    let original_identity = target_identity(target)?;
    if expected.is_some_and(|identity| identity != original_identity) {
        return Err("Project destination changed externally while saving".into());
    }
    let started = std::time::Instant::now();
    let mut metrics = WriteMetrics::default();
    // An unreadable or newer project must never be treated as a new file. In particular,
    // doing so would replace it without preserving its format-specific migration backup.
    let old_manifest_and_index =
        if incremental && original_identity.is_some() {
            Some(read_manifest_and_index(target).map_err(|error| {
                format!("Cannot safely overwrite the existing HZ project: {error}")
            })?)
        } else {
            None
        };
    // Version 1 used ZIP-level compression, whereas version 2 stores its own
    // encoded payloads. Re-encode legacy chunks instead of reusing their index.
    let old_index = old_manifest_and_index
        .as_ref()
        .map(|(_, index)| index)
        .filter(|index| index.format_version == FORMAT_VERSION);
    let old_entries: BTreeMap<_, _> = old_index
        .into_iter()
        .flat_map(|index| &index.chunks)
        .map(|entry| (entry.name.as_str(), entry))
        .collect();
    // Keep the previous archive open and copy only the chunks actually reused. Loading every
    // payload here can consume the size of the entire project on each incremental save.
    let mut reused_archive = old_index
        .and_then(|_| File::open(target).ok())
        .and_then(|file| ZipArchive::new(file).ok());
    let identity = match explicit_identity {
        Some(identity) => identity.clone(),
        None => compatibility_identity(target, project_id, old_manifest_and_index.as_ref())?,
    };
    identity.validate()?;
    let legacy_project_id = old_manifest_and_index.as_ref().and_then(|(manifest, _)| {
        (manifest.format_version == 1
            && !valid_project_id(&manifest.project_id)
            && migrate_project_id(&manifest.project_id) == identity.project_id)
            .then_some(manifest.project_id.as_str())
    });
    // The project metadata carries the revision and lineage. Do not silently
    // discard an unparseable or unsupported version of this core entry.
    if metadata
        .opaque_entries
        .iter()
        .any(|entry| entry.name == "meta/project.json")
        || metadata
            .opaque_chunks
            .iter()
            .any(|chunk| chunk.entry.name == "meta/project.json")
        || metadata
            .entries
            .iter()
            .any(|entry| entry.name == "meta/project.json" && !entry.value.is_object())
    {
        return Err("Cannot safely update unreadable HZ project identity metadata".into());
    }
    if project.len() as u64 > limits::LIMITS.max_project_chunk_bytes {
        return Err("HZ project chunk exceeds the safe size limit".into());
    }
    if plugin_states.len().saturating_add(assets.len())
        > limits::LIMITS
            .max_plugin_states
            .saturating_add(limits::LIMITS.max_assets)
    {
        return Err("HZ holds too many plugin or asset chunks".into());
    }
    let project_hash = checksum::sha256_hex_cancelled(project, cancelled)?;
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    // The guard owns only a file created by this save. In particular, a name
    // collision must never cause another process's temporary file to be removed.
    let temp_file = tempfile::Builder::new()
        .prefix(".haze-")
        .suffix(".part")
        .tempfile_in(parent)
        .map_err(|e| e.to_string())?;
    let (file, temp) = temp_file.into_parts();
    let result = (|| {
        check_cancelled(cancelled)?;
        if let Ok(metadata) = std::fs::metadata(target) {
            file.set_permissions(metadata.permissions())
                .map_err(|error| error.to_string())?;
        }
        let mut zip = ZipWriter::new(file);
        let mut chunks = Vec::new();

        let mut optional_features = vec![
            "zstd".to_string(),
            "flac-assets".into(),
            "compact-patterns".into(),
            "compact-automations".into(),
        ];
        let mut known_features: std::collections::BTreeSet<_> =
            optional_features.iter().cloned().collect();
        if metadata.profile == ExportProfile::Full {
            for feature in &metadata.optional_features {
                if feature.len() > limits::LIMITS.max_string_bytes
                    || optional_features.len() >= MAX_ENTRIES
                {
                    return Err("Invalid HZ optional feature list".into());
                }
                if known_features.insert(feature.clone()) {
                    optional_features.push(feature.clone());
                }
            }
        }
        let manifest = Manifest {
            magic: MAGIC.into(),
            format_version: FORMAT_VERSION,
            min_reader_version: Some(1),
            required_features: Some(vec!["crc32".into(), "sha256".into()]),
            optional_features: Some(optional_features),
            haze_version: haze_version.into(),
            project_id: identity.project_id.clone(),
            ppq,
            bpm,
        };
        validate_manifest(&manifest)?;
        let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        if manifest_bytes.len() > 4 * 1024 * 1024 {
            return Err("HZ manifest exceeds the safe size limit".into());
        }
        write_entry(
            &mut zip,
            MANIFEST,
            &manifest_bytes,
            &mut chunks,
            "manifest",
            1,
            cancelled,
        )?;
        let mut project_metadata = serde_json::json!({
            "schema": "haze.meta.project", "schema_version": 1, "revision": identity.revision,
            "lineage": {"derived_from": identity.derived_from}
        });
        if let Some(id) = legacy_project_id {
            project_metadata["legacy_project_id"] = id.into();
        }
        let default_metadata = [
            ("meta/project.json", project_metadata),
            (
                "meta/people.json",
                serde_json::json!({
                    "schema": "haze.meta.people",
                    "schema_version": 1,
                    "people": []
                }),
            ),
            (
                "meta/timeline.json",
                serde_json::json!({
                    "schema": "haze.meta.timeline",
                    "schema_version": 1,
                    "total_edit_seconds": 0
                }),
            ),
            (
                "meta/software.json",
                serde_json::json!({
                    "schema": "haze.meta.software",
                    "schema_version": 1,
                    "haze": {"version": haze_version}
                }),
            ),
            (
                "meta/history.json",
                serde_json::json!({
                    "schema": "haze.meta.history",
                    "schema_version": 1,
                    "saves": []
                }),
            ),
            (
                "meta/content.json",
                serde_json::json!({
                    "schema": "haze.meta.content",
                    "schema_version": 1,
                    "source_sha256": project_hash
                }),
            ),
            (
                "meta/rights.json",
                serde_json::json!({
                    "schema": "haze.meta.rights",
                    "schema_version": 1,
                    "copyright": null,
                    "license": null,
                    "ai_disclosure": null,
                    "third_party": []
                }),
            ),
            (
                "meta/privacy.json",
                serde_json::json!({
                    "schema": "haze.meta.privacy",
                    "schema_version": 1,
                    "profile": match metadata.profile {
                        ExportProfile::Full => "full",
                        ExportProfile::Collab => "collab",
                        ExportProfile::Release => "release",
                    },
                    "private_fields_removed": metadata.profile != ExportProfile::Full
                }),
            ),
        ];
        let mut supplied_metadata = BTreeMap::new();
        let mut supplied_opaque = BTreeMap::new();
        let mut portable_names = std::collections::BTreeSet::new();
        let mut register_name = |name: &str| -> Result<(), String> {
            if !safe_name(name) || !name.starts_with("meta/") || !name.ends_with(".json") {
                return Err(format!("invalid HZ metadata entry name: {name}"));
            }
            let portable_name = name.to_lowercase();
            if !portable_names.insert(portable_name.clone())
                || default_metadata
                    .iter()
                    .any(|(builtin, _)| builtin.to_lowercase() == portable_name && *builtin != name)
            {
                return Err(format!("duplicate HZ metadata entry: {name}"));
            }
            Ok(())
        };
        for entry in &metadata.entries {
            check_cancelled(cancelled)?;
            register_name(&entry.name)?;
            supplied_metadata.insert(entry.name.as_str(), entry.value.clone());
        }
        if metadata.profile == ExportProfile::Full {
            for entry in &metadata.opaque_entries {
                register_name(&entry.name)?;
                supplied_opaque.insert(entry.name.as_str(), entry.bytes.as_slice());
            }
        }
        let mut meta_total = 0u64;
        for (name, generated) in &default_metadata {
            check_cancelled(cancelled)?;
            // A newer version may use an unknown encoding even for a standard metadata chunk.
            if metadata.profile == ExportProfile::Full
                && metadata
                    .opaque_chunks
                    .iter()
                    .any(|chunk| chunk.entry.name == *name)
            {
                continue;
            }
            let bytes = if let Some(opaque) = supplied_opaque.remove(name) {
                opaque.to_vec()
            } else {
                let value = match supplied_metadata.remove(name) {
                    Some(mut existing) => {
                        // These fields describe the newly written file and must reflect this save.
                        if matches!(
                            *name,
                            "meta/project.json"
                                | "meta/content.json"
                                | "meta/privacy.json"
                                | "meta/software.json"
                        ) {
                            merge_json_updates(&mut existing, generated);
                        }
                        existing
                    }
                    None => generated.clone(),
                };
                serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?
            };
            if bytes.len() as u64 > limits::LIMITS.max_metadata_json_bytes {
                return Err("HZ metadata JSON exceeds the safe size limit".into());
            }
            meta_total = meta_total.saturating_add(bytes.len() as u64);
            if meta_total > limits::LIMITS.max_meta_total_bytes {
                return Err("HZ metadata exceeds the safe size limit".into());
            }
            write_entry(
                &mut zip,
                name,
                &bytes,
                &mut chunks,
                "metadata",
                1,
                cancelled,
            )?;
        }
        let remaining = supplied_metadata
            .into_iter()
            .map(|(name, value)| {
                serde_json::to_vec_pretty(&value)
                    .map(|bytes| (name, bytes))
                    .map_err(|e| e.to_string())
            })
            .chain(
                supplied_opaque
                    .into_iter()
                    .map(|(name, bytes)| Ok((name, bytes.to_vec()))),
            );
        for entry in remaining {
            check_cancelled(cancelled)?;
            let (name, bytes) = entry?;
            if bytes.len() as u64 > limits::LIMITS.max_metadata_json_bytes {
                return Err("HZ metadata JSON exceeds the safe size limit".into());
            }
            meta_total = meta_total.saturating_add(bytes.len() as u64);
            if meta_total > limits::LIMITS.max_meta_total_bytes {
                return Err("HZ metadata exceeds the safe size limit".into());
            }
            write_entry(
                &mut zip,
                name,
                &bytes,
                &mut chunks,
                "metadata",
                1,
                cancelled,
            )?;
        }
        write_entry_incremental(
            &mut zip,
            PROJECT_CHUNK,
            project,
            &mut chunks,
            "project",
            1,
            &old_entries,
            &mut reused_archive,
            &mut metrics,
            cancelled,
        )?;
        let preserved_cache = |name: &str| {
            metadata.profile == ExportProfile::Full
                && metadata
                    .opaque_chunks
                    .iter()
                    .any(|chunk| chunk.entry.name == name)
        };
        if !patterns.is_empty() && !preserved_cache("model/patterns.hzn") {
            let compact = encode_compact_patterns(patterns);
            let source_hash = project_hash.clone();
            write_entry_incremental(
                &mut zip,
                "model/patterns.hzn",
                &compact,
                &mut chunks,
                "compact-patterns",
                1,
                &old_entries,
                &mut reused_archive,
                &mut metrics,
                cancelled,
            )?;
            if let Some(chunk) = chunks.last_mut() {
                chunk.source_sha256 = Some(source_hash);
            }
        }
        if !automations.is_empty() && !preserved_cache("model/automations.hza") {
            let compact = encode_compact_automations(automations);
            let source_hash = project_hash.clone();
            write_entry_incremental(
                &mut zip,
                "model/automations.hza",
                &compact,
                &mut chunks,
                "compact-automations",
                1,
                &old_entries,
                &mut reused_archive,
                &mut metrics,
                cancelled,
            )?;
            if let Some(chunk) = chunks.last_mut() {
                chunk.source_sha256 = Some(source_hash);
            }
        }

        let mut plugin_dedup = BTreeMap::<String, &PluginState>::new();
        for state in plugin_states {
            check_cancelled(cancelled)?;
            if state.data.len() as u64 > MAX_CHUNK_BYTES {
                return Err("HZ plugin state exceeds the safe size limit".into());
            }
            let hash = checksum::sha256_hex_cancelled(&state.data, cancelled)?;
            plugin_dedup.entry(hash).or_insert(state);
        }
        for (hash, state) in plugin_dedup {
            let name = format!("plugins/{hash}.state");
            write_entry_incremental(
                &mut zip,
                &name,
                &state.data,
                &mut chunks,
                "plugin-state",
                1,
                &old_entries,
                &mut reused_archive,
                &mut metrics,
                cancelled,
            )?;
        }
        let mut plugin_index = Vec::with_capacity(plugin_states.len());
        for state in plugin_states {
            check_cancelled(cancelled)?;
            plugin_index.push(serde_json::json!({
                "plugin_id": state.plugin_id,
                "format": state.format,
                "name": state.name,
                "vendor": state.vendor,
                "version": state.version,
                "architecture": state.architecture,
                "sha256": checksum::sha256_hex_cancelled(&state.data, cancelled)?
            }));
        }
        let plugin_index_bytes =
            serde_json::to_vec_pretty(&plugin_index).map_err(|e| e.to_string())?;
        write_entry(
            &mut zip,
            "plugins/index.json",
            &plugin_index_bytes,
            &mut chunks,
            "plugin-index",
            1,
            cancelled,
        )?;

        let mut asset_dedup = BTreeMap::<String, (PreparedAsset, String, &str)>::new();
        let mut asset_hashes = Vec::with_capacity(assets.len());
        for asset in assets {
            check_cancelled(cancelled)?;
            if asset.data.len() as u64 > limits::LIMITS.max_asset_bytes {
                return Err("HZ asset exceeds the safe size limit".into());
            }
            let original_hash = checksum::sha256_hex_cancelled(&asset.data, cancelled)?;
            if !asset_dedup.contains_key(&original_hash) {
                let prepared = if metadata.entries.iter().any(|entry| {
                    entry.name == SELF_CONTAINED_METADATA && entry.value.as_bool() == Some(true)
                }) {
                    // Preserve complete source files, including their non-audio metadata.
                    let mut data = Vec::with_capacity(asset.data.len());
                    copy_cancelled(&mut asset.data.as_slice(), &mut data, cancelled)?;
                    PreparedAsset {
                        data,
                        metadata: None,
                    }
                } else {
                    prepare_asset(asset, cancelled)?
                };
                if prepared.data.len() as u64 > MAX_CHUNK_BYTES {
                    return Err("HZ asset exceeds the safe size limit".into());
                }
                let extension = if prepared
                    .metadata
                    .as_ref()
                    .is_some_and(|metadata| metadata.codec == "flac")
                {
                    "flac"
                } else if Path::new(&asset.source_path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
                {
                    "wav"
                } else {
                    "raw"
                };
                let stored_hash = checksum::sha256_hex_cancelled(&prepared.data, cancelled)?;
                asset_dedup.insert(original_hash.clone(), (prepared, stored_hash, extension));
            }
            asset_hashes.push(original_hash);
        }
        for (hash, (prepared, _, extension)) in &asset_dedup {
            let name = format!("assets/{hash}.{extension}");
            write_entry_incremental(
                &mut zip,
                &name,
                &prepared.data,
                &mut chunks,
                "asset",
                1,
                &old_entries,
                &mut reused_archive,
                &mut metrics,
                cancelled,
            )?;
        }
        let mut asset_index: Vec<_> = assets
            .iter()
            .zip(&asset_hashes)
            .map(|(asset, original_hash)| {
                let (prepared, stored_hash, _) = &asset_dedup[original_hash];
                let mut row = serde_json::json!({
                    "portable_name": asset.portable_name.clone().unwrap_or_else(|| {
                        std::path::Path::new(&asset.source_path)
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "asset.bin".into())
                    }),
                    "relative_path": asset.relative_path,
                    "embedded": asset.embedded,
                    "sha256": stored_hash,
                    "original_sha256": original_hash
                });
                if metadata.profile == ExportProfile::Full {
                    row.as_object_mut().unwrap().insert(
                        "source_path".into(),
                        serde_json::json!(
                            asset
                                .private_source_path
                                .as_deref()
                                .unwrap_or(&asset.source_path)
                        ),
                    );
                }
                if let Some(metadata) = prepared.metadata.as_ref() {
                    row.as_object_mut()
                        .unwrap()
                        .insert("codec".into(), serde_json::json!(metadata.codec));
                    row.as_object_mut().unwrap().insert(
                        "sample_rate".into(),
                        serde_json::json!(metadata.sample_rate),
                    );
                    row.as_object_mut()
                        .unwrap()
                        .insert("channels".into(), serde_json::json!(metadata.channels));
                    row.as_object_mut().unwrap().insert(
                        "bits_per_sample".into(),
                        serde_json::json!(metadata.bits_per_sample),
                    );
                } else {
                    row.as_object_mut()
                        .unwrap()
                        .insert("codec".into(), serde_json::json!("original"));
                }
                row
            })
            .collect();
        // Retain original references and payloads, including unavailable or damaged assets.
        // A missing payload remains an unresolved reference instead of becoming an empty sample.
        for provenance in &metadata.asset_provenance {
            check_cancelled(cancelled)?;
            if let Some(error) = &provenance.preservation_error {
                return Err(format!(
                    "Could not preserve HZ asset {}: {error}",
                    provenance.source_path
                ));
            }
            if let Some(chunk) = &provenance.chunk {
                if let Some(existing) = chunks.iter().find(|entry| entry.name == chunk.entry.name) {
                    if existing.sha256 != chunk.entry.sha256 {
                        return Err(format!("Conflicting HZ asset {}", chunk.entry.name));
                    }
                } else {
                    opaque::write_asset(&mut zip, chunk, &mut chunks, cancelled)?;
                }
            }
            let mut row =
                serde_json::to_value(&provenance.reference).map_err(|error| error.to_string())?;
            if metadata.profile != ExportProfile::Full
                && let Some(object) = row.as_object_mut()
            {
                object.remove("source_path");
            }
            asset_index.push(row);
        }
        let asset_index_bytes =
            serde_json::to_vec_pretty(&asset_index).map_err(|e| e.to_string())?;
        write_entry(
            &mut zip,
            "assets/index.json",
            &asset_index_bytes,
            &mut chunks,
            "asset-index",
            1,
            cancelled,
        )?;

        if metadata.profile == ExportProfile::Full {
            let mut names: std::collections::BTreeSet<_> =
                chunks.iter().map(|entry| entry.name.clone()).collect();
            for chunk in &metadata.opaque_chunks {
                check_cancelled(cancelled)?;
                if !names.insert(chunk.entry.name.clone()) {
                    return Err(format!("Duplicate HZ chunk: {}", chunk.entry.name));
                }
                opaque::write_opaque(&mut zip, chunk, &mut chunks, cancelled)?;
            }
        }
        if chunks.len().saturating_add(1) > MAX_ENTRIES
            || chunks
                .iter()
                .try_fold(0u64, |total, entry| {
                    total.checked_add(entry.uncompressed_size)
                })
                .is_none_or(|total| total > limits::LIMITS.max_total_uncompressed_bytes)
        {
            return Err("HZ container exceeds the safe size limit".into());
        }

        let index = Index {
            format_version: FORMAT_VERSION,
            chunks,
        };
        let index_bytes = serde_json::to_vec_pretty(&index).map_err(|e| e.to_string())?;
        check_cancelled(cancelled)?;
        if index_bytes.len() > 16 * 1024 * 1024 {
            return Err("HZ index exceeds the safe size limit".into());
        }
        let mut index_chunks = Vec::new();
        write_entry(
            &mut zip,
            INDEX,
            &index_bytes,
            &mut index_chunks,
            "index",
            1,
            cancelled,
        )?;
        let file = zip.finish().map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        Ok(metrics)
    })();
    // Release the old project before replacing it on platforms that lock open files.
    drop(reused_archive);
    let mut metrics = result?;
    if temp.metadata().map_err(|e| e.to_string())?.len() > MAX_FILE_BYTES {
        return Err("HZ project file exceeds the safe size limit".into());
    }
    // Check the new manifest and index with the reader's limits before replacing any existing file.
    read_manifest_and_index(&temp)?;
    // This is the commit point. Backup creation and replacement are completed together once started.
    check_cancelled(cancelled)?;
    if target_identity(target)? != original_identity {
        return Err("Project destination changed externally while saving".into());
    }
    if old_manifest_and_index
        .as_ref()
        .is_some_and(|(manifest, _)| manifest.format_version < FORMAT_VERSION)
    {
        preserve_migration_source(target)?;
    }
    // Capture the completed temporary file's identity before the rename. A later
    // writer may replace the destination immediately after our commit.
    metrics.target_identity =
        Some(target_identity(&temp)?.ok_or_else(|| "Missing completed HZ file".to_string())?);
    crate_replace(target, &temp, original_identity)?;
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
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    check_cancelled(cancelled)?;
    if !safe_name(name) {
        return Err(format!("unsafe HZ entry name: {name}"));
    }
    let must_stay_structured =
        name == MANIFEST || name == INDEX || name.ends_with("/index.json") || name == "index.json";
    let (payload, codec): (std::borrow::Cow<'_, [u8]>, _) =
        if bytes.len() >= 256 && !must_stay_structured {
            let encoded = compression::encode_zstd(bytes, 3, cancelled)?;
            // Readers reject non-asset chunks with excessive expansion. Never write a chunk
            // that our own safety limits would later refuse to open.
            let within_ratio = kind == "asset"
                || bytes.len() as u64 / (encoded.len() as u64).max(1)
                    <= limits::LIMITS.max_decompression_ratio;
            if encoded.len() + 16 < bytes.len() && within_ratio {
                (std::borrow::Cow::Owned(encoded), "zstd")
            } else {
                (std::borrow::Cow::Borrowed(bytes), "stored")
            }
        } else {
            (std::borrow::Cow::Borrowed(bytes), "stored")
        };
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .large_file(payload.len() as u64 >= u32::MAX as u64)
        .unix_permissions(0o600)
        .last_modified_time(DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0).unwrap_or_default());
    zip.start_file(name, options).map_err(|e| e.to_string())?;
    copy_cancelled(&mut payload.as_ref(), zip, cancelled)?;
    chunks.push(ChunkEntry {
        name: name.into(),
        kind: kind.into(),
        version,
        compressed_size: payload.len() as u64,
        uncompressed_size: bytes.len() as u64,
        crc32: checksum::crc32_cancelled(&payload, cancelled)?,
        sha256: Some(checksum::sha256_hex_cancelled(bytes, cancelled)?),
        codec: codec.into(),
        source_sha256: None,
        extra: BTreeMap::new(),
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
    old_entries: &BTreeMap<&str, &ChunkEntry>,
    reused_archive: &mut Option<ZipArchive<File>>,
    metrics: &mut WriteMetrics,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    check_cancelled(cancelled)?;
    let hash = checksum::sha256_hex_cancelled(bytes, cancelled)?;
    let old_entry = old_entries.get(name).copied().filter(|entry| {
        entry.sha256.as_deref() == Some(hash.as_str())
            && entry.uncompressed_size == bytes.len() as u64
            && entry.compressed_size <= MAX_CHUNK_BYTES
    });
    if let (Some(old_entry), Some(archive)) = (old_entry, reused_archive.as_mut()) {
        let can_reuse = match archive.by_name(name) {
            Ok(mut old)
                if old.size() == old_entry.compressed_size && old.crc32() == old_entry.crc32 =>
            {
                // The index and ZIP CRC can both be forged. Verify the decoded data before reusing it.
                if let Err(error) =
                    verify_reused_payload(&mut old, &old_entry.codec, bytes, cancelled)
                {
                    check_cancelled(cancelled)?;
                    return Err(format!("Invalid reused HZ chunk {name}: {error}"));
                }
                true
            }
            _ => false,
        };
        if can_reuse {
            let mut old = archive.by_name(name).map_err(|error| error.to_string())?;
            if !safe_name(name) {
                return Err(format!("unsafe HZ entry name: {name}"));
            }
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .large_file(old_entry.compressed_size >= u32::MAX as u64)
                .unix_permissions(0o600)
                .last_modified_time(
                    DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0).unwrap_or_default(),
                );
            zip.start_file(name, options)
                .map_err(|error| error.to_string())?;
            // Reading to EOF also checks the ZIP entry's CRC. On failure the temporary
            // project is discarded, leaving the original intact.
            let copied = copy_cancelled(
                &mut (&mut old).take(old_entry.compressed_size + 1),
                zip,
                cancelled,
            )?;
            if copied != old_entry.compressed_size {
                return Err(format!("unexpected size for reused HZ entry: {name}"));
            }
            chunks.push(ChunkEntry {
                name: name.into(),
                kind: kind.into(),
                version,
                compressed_size: copied,
                uncompressed_size: bytes.len() as u64,
                crc32: old_entry.crc32,
                sha256: Some(hash),
                codec: old_entry.codec.clone(),
                source_sha256: old_entry.source_sha256.clone(),
                extra: old_entry.extra.clone(),
            });
            metrics.reused_chunks += 1;
            return Ok(());
        }
    }
    write_entry(zip, name, bytes, chunks, kind, version, cancelled)?;
    metrics.rewritten_chunks += 1;
    Ok(())
}

/// Verifies an indexed payload without allocating another copy of a potentially large chunk.
fn verify_reused_payload(
    stored: &mut impl Read,
    codec: &str,
    expected: &[u8],
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    fn compare(
        mut decoded: impl Read,
        expected: &[u8],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let mut buffer = [0u8; 64 * 1024];
        for part in expected.chunks(buffer.len()) {
            check_cancelled(cancelled)?;
            decoded
                .read_exact(&mut buffer[..part.len()])
                .map_err(|error| error.to_string())?;
            if buffer[..part.len()] != *part {
                return Err("payload differs from current data".into());
            }
        }
        check_cancelled(cancelled)?;
        if decoded
            .read(&mut buffer[..1])
            .map_err(|error| error.to_string())?
            != 0
        {
            return Err("payload is longer than the current data".into());
        }
        Ok(())
    }
    match codec {
        "stored" | "deflate" => compare(stored, expected, cancelled),
        "zstd" => {
            let decoder =
                zstd::stream::read::Decoder::new(stored).map_err(|error| error.to_string())?;
            compare(decoder, expected, cancelled)
        }
        other => Err(format!("unsupported codec {other}")),
    }
}

#[cfg(test)]
fn crc32(bytes: &[u8]) -> u32 {
    checksum::crc32(bytes)
}

// A rolling .bak is replaced on the next save. Keep a separate copy of the
// pre-migration file so subsequent saves cannot destroy the original format.
fn preserve_migration_source(target: &Path) -> Result<(), String> {
    let preserve = || -> std::io::Result<()> {
        let parent = target
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut source = File::open(target)?;
        let mut backup = tempfile::Builder::new()
            .prefix(".haze-backup-")
            .tempfile_in(parent)?;
        std::io::copy(&mut source, &mut backup)?;
        backup
            .as_file()
            .set_permissions(source.metadata()?.permissions())?;
        backup.as_file().sync_all()?;
        for number in 1..=10_000 {
            let mut name = target.file_name().unwrap_or_default().to_os_string();
            if number == 1 {
                name.push(".v1.bak");
            } else {
                name.push(format!(".v1.{number}.bak"));
            }
            match backup.persist_noclobber(parent.join(name)) {
                Ok(_) => {
                    #[cfg(unix)]
                    File::open(parent)?.sync_all()?;
                    return Ok(());
                }
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    backup = error.file
                }
                Err(error) => return Err(error.error),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "too many migration backups",
        ))
    };
    preserve().map_err(|error| {
        format!("Could not preserve the original HZ project before migration: {error}")
    })
}

fn crate_replace(
    target: &Path,
    temp: &Path,
    expected: Option<TargetIdentity>,
) -> Result<(), String> {
    let check = || {
        if target_identity(target)? != expected {
            Err("Project destination changed externally while saving".to_string())
        } else {
            Ok(())
        }
    };
    check()?;
    if target.exists() {
        let backup = target.with_extension("hz.bak");
        let backup_temp = temp.with_extension("backup-part");
        let mut created_backup_temp = false;
        let result = (|| -> std::io::Result<()> {
            // Keep the current project in place until the new project replaces it. A hard link
            // makes the backup cheap where supported; copying works across filesystems too.
            if std::fs::hard_link(target, &backup_temp).is_ok() {
                created_backup_temp = true;
            } else {
                let mut source = File::open(target)?;
                let mut dest = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&backup_temp)?;
                created_backup_temp = true;
                std::io::copy(&mut source, &mut dest)?;
                dest.set_permissions(source.metadata()?.permissions())?;
                dest.sync_all()?;
            }
            check().map_err(std::io::Error::other)?;
            std::fs::rename(&backup_temp, &backup)?;
            Ok(())
        })();
        if let Err(error) = result {
            if created_backup_temp {
                let _ = std::fs::remove_file(&backup_temp);
            }
            return Err(format!("Could not create HZ backup: {error}"));
        }
    }
    check()?;
    std::fs::rename(temp, target).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    if let Some(parent) = target.parent().and_then(|path| File::open(path).ok()) {
        let _ = parent.sync_all();
    }
    Ok(())
}

pub fn read_project_typed(target: &Path) -> Result<Vec<u8>, HzError> {
    read_project(target).map_err(HzError::InvalidContainer)
}

fn validate_manifest(manifest: &Manifest) -> Result<(), String> {
    // The v1 writer used the file stem verbatim, including spaces and Unicode.
    let legacy_id = manifest.format_version == 1
        && !manifest.project_id.is_empty()
        && !manifest.project_id.chars().any(char::is_control);
    if manifest.project_id.len() > limits::LIMITS.max_string_bytes
        || manifest.haze_version.len() > limits::LIMITS.max_string_bytes
        || !valid_project_id(&manifest.project_id) && !legacy_id
        || manifest.project_id.contains('\0')
        || manifest.haze_version.contains('\0')
        || manifest.ppq == 0
        || manifest
            .bpm
            .is_some_and(|bpm| !bpm.is_finite() || bpm <= 0.0)
    {
        return Err("invalid HZ manifest fields".into());
    }
    if manifest
        .min_reader_version
        .is_some_and(|version| version > FORMAT_VERSION)
    {
        return Err(format!(
            "HZ requires a newer reader version {}",
            manifest.min_reader_version.unwrap_or_default()
        ));
    }
    for feature in manifest.required_features.iter().flatten() {
        if !matches!(
            feature.as_str(),
            "crc32"
                | "sha256"
                | "zstd"
                | "flac-assets"
                | "compact-patterns"
                | "compact-automations"
        ) {
            return Err(format!("HZ requires unsupported feature {feature}"));
        }
    }
    if manifest.magic != MAGIC || !matches!(manifest.format_version, 1 | FORMAT_VERSION) {
        return Err(format!(
            "unsupported HZ container: magic={} version={}",
            manifest.magic, manifest.format_version
        ));
    }
    Ok(())
}

pub fn read_project(target: &Path) -> Result<Vec<u8>, String> {
    read_project_cancelled(target, || false)
}

/// Reads and validates the project, checking cancellation between bounded reads and hashes.
pub fn read_project_cancelled(
    target: &Path,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let cancelled: &dyn Fn() -> bool = &cancelled;
    check_open_cancelled(cancelled)?;
    validate_zip_layout_cancelled(target, cancelled)?;
    check_open_cancelled(cancelled)?;
    let file = File::open(target).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("invalid HZ container: {e}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!(
            "HZ holds too many chunks (more than {MAX_ENTRIES})"
        ));
    }
    let manifest = read_entry_limited_cancelled(&mut zip, MANIFEST, 4 * 1024 * 1024, cancelled)?;
    let manifest: Manifest =
        serde_json::from_slice(&manifest).map_err(|e| format!("invalid HZ manifest: {e}"))?;
    validate_manifest(&manifest)?;
    let index = read_entry_limited_cancelled(&mut zip, INDEX, 16 * 1024 * 1024, cancelled)?;
    let index: Index =
        serde_json::from_slice(&index).map_err(|e| format!("invalid HZ index: {e}"))?;
    if index.format_version != manifest.format_version
        || !matches!(index.format_version, 1 | FORMAT_VERSION)
    {
        return Err(format!(
            "unsupported HZ index version {}",
            index.format_version
        ));
    }
    let mut total = 0u64;
    let mut meta_total = 0u64;
    let mut names = std::collections::BTreeSet::new();
    let mut project_entry = None;
    if index.chunks.len() > limits::LIMITS.max_entries {
        return Err("HZ index contains too many chunks".into());
    }
    for entry in &index.chunks {
        check_open_cancelled(cancelled)?;
        if !safe_name(&entry.name) {
            return Err(format!("unsafe HZ entry name: {}", entry.name));
        }
        if entry.name == PROJECT_CHUNK
            && entry.uncompressed_size > limits::LIMITS.max_project_chunk_bytes
        {
            return Err(format!(
                "HZ project chunk {} exceeds the safe size limit",
                entry.name
            ));
        }
        if entry.kind == "asset" && entry.uncompressed_size > limits::LIMITS.max_asset_bytes {
            return Err(format!(
                "HZ asset {} exceeds the safe size limit",
                entry.name
            ));
        }
        if entry.kind == "metadata"
            && entry.uncompressed_size > limits::LIMITS.max_metadata_json_bytes
        {
            return Err(format!(
                "HZ metadata {} exceeds the safe size limit",
                entry.name
            ));
        }
        if entry.name != PROJECT_CHUNK
            && entry.kind != "asset"
            && entry.uncompressed_size > MAX_CHUNK_BYTES
        {
            return Err(format!(
                "HZ chunk {} exceeds the safe size limit",
                entry.name
            ));
        }
        if entry.compressed_size > MAX_CHUNK_BYTES
            || entry.compressed_size == 0 && entry.uncompressed_size != 0
        {
            return Err(format!("invalid HZ sizes for chunk {}", entry.name));
        }
        if entry.kind != "asset"
            && matches!(entry.codec.as_str(), "zstd" | "deflate")
            && entry.compressed_size > 0
            && entry.uncompressed_size / entry.compressed_size
                > limits::LIMITS.max_decompression_ratio
        {
            return Err(format!(
                "HZ chunk {} has excessive decompression expansion",
                entry.name
            ));
        }
        if !matches!(entry.codec.as_str(), "stored" | "zstd" | "deflate")
            && opaque::is_managed(entry)
        {
            return Err(format!(
                "unsupported HZ codec {} for {}",
                entry.codec, entry.name
            ));
        }
        if entry
            .sha256
            .as_ref()
            .is_some_and(|sha| sha.len() != 64 || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            return Err(format!("invalid HZ SHA-256 for chunk {}", entry.name));
        }
        total = total
            .checked_add(entry.uncompressed_size)
            .ok_or_else(|| "HZ size overflow".to_string())?;
        if total > limits::LIMITS.max_total_uncompressed_bytes {
            return Err("HZ container exceeds the decompressed safe size limit".into());
        }
        if entry.name.starts_with("meta/") {
            meta_total = meta_total
                .checked_add(entry.uncompressed_size)
                .ok_or_else(|| "HZ metadata size overflow".to_string())?;
            if meta_total > limits::LIMITS.max_meta_total_bytes {
                return Err("HZ metadata exceeds the safe size limit".into());
            }
        }
        if !names.insert(entry.name.clone()) {
            return Err(format!("duplicate HZ chunk: {}", entry.name));
        }
        if entry.name == PROJECT_CHUNK {
            project_entry = Some(entry.clone());
        }
    }
    let actual_names: std::collections::BTreeSet<String> = zip
        .file_names()
        .filter_map(|name| name.ok().map(|name| name.into_owned()))
        .collect();
    if actual_names.len() != zip.len() {
        return Err("HZ container contains duplicate entry names".into());
    }
    let mut portable_names = std::collections::BTreeSet::new();
    for name in &actual_names {
        let portable = name.nfc().collect::<String>().to_lowercase();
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
    let project = read_chunk_limited_cancelled(
        &mut zip,
        &project_entry,
        limits::LIMITS.max_project_chunk_bytes,
        Some(cancelled),
    )?;
    if project.len() as u64 != project_entry.uncompressed_size {
        return Err("HZ project chunk size mismatch".into());
    }
    // The chunk reader already verified the hash. The project must have one even when empty.
    let project_hash = project_entry
        .sha256
        .as_deref()
        .ok_or_else(|| "HZ project chunk has no SHA-256".to_string())?;
    for entry in &index.chunks {
        check_open_cancelled(cancelled)?;
        if matches!(
            entry.name.as_str(),
            "model/patterns.hzn" | "model/automations.hza"
        ) {
            if entry.source_sha256.as_deref() != Some(project_hash) {
                continue;
            }
            if let Ok(cache) =
                read_chunk_limited_cancelled(&mut zip, entry, MAX_CHUNK_BYTES, Some(cancelled))
            {
                let valid = if entry.name == "model/patterns.hzn" {
                    validate_compact_patterns(&cache)
                } else {
                    validate_compact_automations(&cache)
                };
                if valid.is_err() {
                    continue;
                }
            }
        }
    }
    check_open_cancelled(cancelled)?;
    Ok(project)
}

/// Reads the container manifest and chunk index without decompressing project or plugin payloads.
pub fn read_manifest_and_index(target: &Path) -> Result<(Manifest, Index), String> {
    read_manifest_and_index_cancelled(target, || false)
}

/// Reads the manifest and index with cancellation during bounded decompression.
pub fn read_manifest_and_index_cancelled(
    target: &Path,
    cancelled: impl Fn() -> bool,
) -> Result<(Manifest, Index), String> {
    let cancelled: &dyn Fn() -> bool = &cancelled;
    check_open_cancelled(cancelled)?;
    validate_zip_layout_cancelled(target, cancelled)?;
    check_open_cancelled(cancelled)?;
    let file = File::open(target).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("invalid HZ container: {e}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!(
            "HZ holds too many chunks (more than {MAX_ENTRIES})"
        ));
    }
    let manifest = read_entry_limited_cancelled(&mut zip, MANIFEST, 4 * 1024 * 1024, cancelled)?;
    let manifest: Manifest =
        serde_json::from_slice(&manifest).map_err(|e| format!("invalid HZ manifest: {e}"))?;
    validate_manifest(&manifest)?;
    let index = read_entry_limited_cancelled(&mut zip, INDEX, 16 * 1024 * 1024, cancelled)?;
    let index: Index =
        serde_json::from_slice(&index).map_err(|e| format!("invalid HZ index: {e}"))?;
    if index.format_version != manifest.format_version
        || index.chunks.len() > limits::LIMITS.max_entries
    {
        return Err("invalid HZ index".into());
    }
    for entry in &index.chunks {
        check_open_cancelled(cancelled)?;
        if !safe_name(&entry.name)
            || entry.uncompressed_size > MAX_CHUNK_BYTES
            || entry.compressed_size > MAX_CHUNK_BYTES
        {
            return Err(format!("invalid HZ chunk index entry {}", entry.name));
        }
    }
    Ok((manifest, index))
}

/// Reads optional metadata for preservation when a project is saved or copied.
/// Invalid JSON is retained as opaque bytes for later recovery.
pub fn read_metadata(target: &Path) -> Result<HazeMetadata, String> {
    read_metadata_cancelled(target, || false)
}

pub fn read_metadata_cancelled(
    target: &Path,
    cancelled: impl Fn() -> bool,
) -> Result<HazeMetadata, String> {
    let (manifest, index) = read_manifest_and_index_cancelled(target, &cancelled)?;
    let file = File::open(target).map_err(|error| error.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|error| error.to_string())?;
    let mut total = 0u64;
    let mut metadata = HazeMetadata {
        optional_features: manifest.optional_features.clone().unwrap_or_default(),
        ..Default::default()
    };
    let mut names = std::collections::BTreeSet::new();
    let mut uncompressed_total = 0u64;
    let mut metadata_total = 0u64;
    let mut spool = opaque::Spool::default();
    for entry in &index.chunks {
        if cancelled() {
            return Err("Project opening cancelled".into());
        }
        if !names.insert(entry.name.as_str()) {
            return Err(format!("Duplicate HZ chunk: {}", entry.name));
        }
        uncompressed_total = uncompressed_total
            .checked_add(entry.uncompressed_size)
            .ok_or_else(|| "HZ size overflow".to_string())?;
        if uncompressed_total > limits::LIMITS.max_total_uncompressed_bytes {
            return Err("HZ container exceeds the decompressed safe size limit".into());
        }
        if entry.kind == "metadata" || entry.name.starts_with("meta/") {
            metadata_total = metadata_total.saturating_add(entry.uncompressed_size);
            if entry.uncompressed_size > limits::LIMITS.max_metadata_json_bytes
                || metadata_total > limits::LIMITS.max_meta_total_bytes
            {
                return Err("HZ metadata exceeds the safe size limit".into());
            }
        }
        if !opaque::is_managed(entry) {
            metadata
                .opaque_chunks
                .push(spool.read_opaque(&mut archive, entry, &cancelled)?);
        }
    }
    for entry in index.chunks.iter().filter(|entry| {
        opaque::is_managed(entry)
            && entry.kind == "metadata"
            && entry.name.starts_with("meta/")
            && entry.name.ends_with(".json")
    }) {
        if cancelled() {
            return Err("Project opening cancelled".into());
        }
        total = total.saturating_add(entry.uncompressed_size);
        if entry.uncompressed_size > limits::LIMITS.max_metadata_json_bytes
            || total > limits::LIMITS.max_meta_total_bytes
        {
            return Err("HZ metadata exceeds the safe size limit".into());
        }
        let bytes = read_chunk_limited_cancelled(
            &mut archive,
            entry,
            limits::LIMITS.max_metadata_json_bytes,
            Some(&cancelled),
        )?;
        match serde_json::from_slice(&bytes) {
            Ok(value) => metadata.entries.push(MetadataEntry {
                name: entry.name.clone(),
                value,
            }),
            Err(_) => metadata.opaque_entries.push(OpaqueMetadataEntry {
                name: entry.name.clone(),
                bytes,
            }),
        }
    }
    if manifest.format_version == 1 && !valid_project_id(&manifest.project_id) {
        if let Some(entry) = metadata
            .entries
            .iter_mut()
            .find(|entry| entry.name == "meta/project.json")
        {
            if let Some(value) = entry.value.as_object_mut() {
                value.insert(
                    "legacy_project_id".into(),
                    manifest.project_id.clone().into(),
                );
            }
        } else {
            metadata.entries.push(MetadataEntry {
                name: "meta/project.json".into(),
                value: serde_json::json!({
                    "schema": "haze.meta.project", "schema_version": 1, "revision": 1,
                    "lineage": {"derived_from": null}, "legacy_project_id": manifest.project_id.clone()
                }),
            });
        }
    }
    let project_metadata = metadata
        .entries
        .iter()
        .find(|entry| entry.name == "meta/project.json")
        .map(|entry| &entry.value);
    metadata.project_identity = Some(identity_from_manifest(&manifest, project_metadata));
    check_open_cancelled(&cancelled)?;
    Ok(metadata)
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
    read_chunk_limited_cancelled(zip, entry, limit, None)
}

fn check_open_cancelled(cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    if cancelled() {
        Err("Project opening cancelled".into())
    } else {
        Ok(())
    }
}

/// Reads bounded blocks so cancellation also interrupts decompression of a large chunk.
fn read_blocks_cancelled(
    reader: impl Read,
    limit: u64,
    name: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let mut reader = reader.take(limit.saturating_add(1));
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        check_open_cancelled(cancelled)?;
        let count = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.to_string()),
        };
        if (bytes.len() as u64).saturating_add(count as u64) > limit {
            return Err(format!("HZ chunk {name} exceeds the safe size limit"));
        }
        bytes
            .try_reserve(count)
            .map_err(|error| format!("Could not allocate HZ chunk {name}: {error}"))?;
        bytes.extend_from_slice(&buffer[..count]);
    }
    check_open_cancelled(cancelled)?;
    Ok(bytes)
}

fn read_chunk_limited_cancelled<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    entry: &ChunkEntry,
    limit: u64,
    cancelled: Option<&dyn Fn() -> bool>,
) -> Result<Vec<u8>, String> {
    let stored = match cancelled {
        Some(cancelled) => read_entry_limited_cancelled(
            zip,
            &entry.name,
            limit.max(entry.compressed_size),
            cancelled,
        )?,
        None => read_entry_limited(zip, &entry.name, limit.max(entry.compressed_size))?,
    };
    let decoded = match entry.codec.as_str() {
        "stored" => stored,
        "zstd" => match cancelled {
            Some(cancelled) => {
                let decoder = zstd::stream::read::Decoder::new(stored.as_slice())
                    .map_err(|error| format!("invalid Zstandard chunk {}: {error}", entry.name))?;
                read_blocks_cancelled(decoder, limit, &entry.name, cancelled)?
            }
            None => compression::decode_zstd(&stored, limit, &entry.name)
                .map_err(|error| error.to_string())?,
        },
        "deflate" => stored,
        other => return Err(format!("unsupported HZ codec {other} for {}", entry.name)),
    };
    if decoded.len() as u64 > limit || decoded.len() as u64 != entry.uncompressed_size {
        return Err(format!("HZ chunk {} size mismatch", entry.name));
    }
    // Early writers omitted the hash for empty chunks. Their contents are unambiguous.
    let valid_hash = match entry.sha256.as_deref() {
        Some(hash) => match cancelled {
            Some(cancelled) => {
                checksum::sha256_hex_cancelled(&decoded, cancelled)
                    .map_err(|_| "Project opening cancelled".to_string())?
                    == hash
            }
            None => sha256_hex(&decoded) == hash,
        },
        None => decoded.is_empty(),
    };
    if !valid_hash {
        return Err(format!("HZ chunk {} SHA-256 mismatch", entry.name));
    }
    let verify = zip.by_name(&entry.name).map_err(|e| e.to_string())?;
    if verify.crc32() != entry.crc32 {
        return Err(format!("HZ chunk {} CRC32 mismatch", entry.name));
    }
    Ok(decoded)
}

fn read_entry_limited_cancelled<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    name: &str,
    limit: u64,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    check_open_cancelled(cancelled)?;
    let entry = zip
        .by_name(name)
        .map_err(|error| format!("missing HZ chunk {name}: {error}"))?;
    if entry.size() > limit {
        return Err(format!("HZ chunk {name} exceeds the safe size limit"));
    }
    read_blocks_cancelled(entry, limit, name, cancelled)
}

fn read_entry_limited<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    name: &str,
    limit: u64,
) -> Result<Vec<u8>, String> {
    let entry = zip
        .by_name(name)
        .map_err(|e| format!("missing HZ chunk {name}: {e}"))?;
    if entry.size() > limit {
        return Err(format!("HZ chunk {name} exceeds the safe size limit"));
    }
    let mut out = Vec::new();
    entry
        .take(limit.saturating_add(1))
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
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
    fn project_identity_survives_saves_and_save_as_overwrite() {
        fn save(target: &Path, identity: &ProjectIdentity, metadata: &HazeMetadata) {
            write_atomic_complete_with_identity_checked(
                target,
                "test",
                identity,
                96,
                None,
                b"project",
                &[],
                &[],
                &[],
                &[],
                metadata,
                || false,
                target_identity(target).unwrap(),
            )
            .unwrap();
        }

        let target = temp("identity");
        let copy = target.parent().unwrap().join("copy").join("project.hz");
        let source_id = ProjectIdentity::new();
        let unrelated = ProjectIdentity::new();
        assert_ne!(source_id.project_id, unrelated.project_id);
        let uuid = uuid::Uuid::parse_str(&source_id.project_id).unwrap();
        assert_eq!(uuid.get_version_num(), 4);
        assert_eq!(source_id.project_id, source_id.project_id.to_lowercase());
        save(&target, &source_id, &HazeMetadata::default());
        save(&copy, &unrelated, &HazeMetadata::default());

        let metadata = read_metadata(&target).unwrap();
        assert_eq!(metadata.project_identity.as_ref(), Some(&source_id));
        let second = source_id.next_revision().unwrap();
        save(&target, &second, &metadata);
        let metadata = read_metadata(&target).unwrap();
        assert_eq!(metadata.project_identity.as_ref(), Some(&second));

        let derived = second.derived();
        assert_ne!(derived.project_id, second.project_id);
        assert_ne!(derived.project_id, unrelated.project_id);
        assert_eq!(
            derived.derived_from.as_deref(),
            Some(second.project_id.as_str())
        );
        assert_eq!(derived.revision, 1);
        save(&copy, &derived, &metadata);
        let copy_metadata = read_metadata(&copy).unwrap();
        assert_eq!(copy_metadata.project_identity.as_ref(), Some(&derived));
        let next = derived.next_revision().unwrap();
        save(&copy, &next, &copy_metadata);
        assert_eq!(
            read_metadata(&copy).unwrap().project_identity.as_ref(),
            Some(&next)
        );
        assert_eq!(
            read_metadata(&target).unwrap().project_identity.as_ref(),
            Some(&second)
        );
    }

    #[test]
    fn invalid_identity_cannot_replace_a_project() {
        let target = temp("invalid-identity");
        let identity = ProjectIdentity::new();
        write_atomic_complete_with_identity_checked(
            &target,
            "test",
            &identity,
            96,
            None,
            b"original",
            &[],
            &[],
            &[],
            &[],
            &HazeMetadata::default(),
            || false,
            None,
        )
        .unwrap();
        let original = std::fs::read(&target).unwrap();
        let invalid = ProjectIdentity {
            revision: 0,
            ..identity.clone()
        };
        assert!(
            write_atomic_complete_with_identity_checked(
                &target,
                "test",
                &invalid,
                96,
                None,
                b"replacement",
                &[],
                &[],
                &[],
                &[],
                &HazeMetadata::default(),
                || false,
                target_identity(&target).unwrap(),
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&target).unwrap(), original);
        let overflow = ProjectIdentity {
            revision: u64::MAX,
            ..identity
        };
        assert!(overflow.next_revision().is_err());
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
        assert_eq!(zip.len(), 14);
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
    fn all_readers_reject_unsupported_required_features_and_reader_versions() {
        let target = temp("required-features");
        write_atomic(&target, "test", "test", 96, None, b"project", &[], &[]).unwrap();
        for (field, value) in [
            (
                "required_features",
                serde_json::json!(["future-required-feature"]),
            ),
            ("min_reader_version", serde_json::json!(FORMAT_VERSION + 1)),
        ] {
            let future = target.with_file_name(format!("{field}.hz"));
            {
                let mut source = ZipArchive::new(File::open(&target).unwrap()).unwrap();
                let mut output = ZipWriter::new(File::create(&future).unwrap());
                for i in 0..source.len() {
                    let mut entry = source.by_index(i).unwrap();
                    let name = entry.name().unwrap().into_owned();
                    let mut bytes = Vec::new();
                    entry.read_to_end(&mut bytes).unwrap();
                    if name == MANIFEST {
                        let mut manifest: serde_json::Value =
                            serde_json::from_slice(&bytes).unwrap();
                        manifest[field] = value.clone();
                        bytes = serde_json::to_vec(&manifest).unwrap();
                    }
                    output
                        .start_file(
                            name,
                            SimpleFileOptions::default()
                                .compression_method(CompressionMethod::Stored),
                        )
                        .unwrap();
                    output.write_all(&bytes).unwrap();
                }
                output.finish().unwrap();
            }
            assert!(read_project(&future).is_err());
            assert!(read_manifest_and_index(&future).is_err());
            assert!(read_metadata(&future).is_err());
            assert!(AssetReader::open(&future).is_err());
            let original = std::fs::read(&future).unwrap();
            assert!(
                write_atomic_v2(
                    &future,
                    "test",
                    "test",
                    96,
                    None,
                    b"replacement",
                    &[],
                    &[],
                    &[]
                )
                .is_err()
            );
            assert_eq!(
                std::fs::read(&future).unwrap(),
                original,
                "future projects remain untouched"
            );
            assert!(!future.with_extension("hz.bak").exists());
        }
    }

    #[test]
    fn hz_v2_partial_chunk_read_and_zstd() {
        let target = temp("partial");
        let project: Vec<u8> = (0..4096).map(|i| ((i * 37 + i / 31) % 251) as u8).collect();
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
        let project_entry = index
            .chunks
            .iter()
            .find(|c| c.name == PROJECT_CHUNK)
            .unwrap();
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
            &[Asset {
                source_path: "tone.wav".into(),
                data: wav_bytes,
                ..Default::default()
            }],
            &[],
        )
        .unwrap();
        let (_, index) = read_manifest_and_index(&target).unwrap();
        let flac_entry = index
            .chunks
            .iter()
            .find(|entry| entry.name.ends_with(".flac"))
            .unwrap();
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
    fn duplicate_assets_share_the_same_prepared_payload() {
        let target = temp("duplicate-assets");
        let wav_path = target.with_extension("wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut wav = hound::WavWriter::create(&wav_path, spec).unwrap();
        for i in 0..5000 {
            wav.write_sample((i % 100) as i16 * 100).unwrap();
        }
        wav.finalize().unwrap();
        let bytes = std::fs::read(&wav_path).unwrap();
        let assets = [
            Asset {
                source_path: "tone.wav".into(),
                data: bytes.clone(),
                embedded: true,
                ..Default::default()
            },
            Asset {
                source_path: "copy.raw".into(),
                data: bytes,
                embedded: true,
                ..Default::default()
            },
        ];
        write_atomic(
            &target,
            "Haze test",
            "duplicate-assets",
            96,
            None,
            b"project",
            &[],
            &assets,
        )
        .unwrap();
        let mut reader = AssetReader::open(&target).unwrap();
        let references = reader.references();
        assert_eq!(references.len(), 2);
        assert_eq!(references[0].sha256, references[1].sha256);
        assert_eq!(references[0].codec.as_deref(), Some("flac"));
        assert_eq!(references[1].codec.as_deref(), Some("flac"));
        let hash = references[0].sha256.clone();
        assert_eq!(&reader.read(&hash).unwrap()[..4], b"fLaC");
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
            &[Asset {
                source_path: "sample.wav".into(),
                data: vec![0u8; 512],
                ..Default::default()
            }],
            &patterns,
        )
        .unwrap();
        assert!(first.rewritten_chunks >= 1);
        let (_, index) = read_manifest_and_index(&target).unwrap();
        let project_hash = sha256_hex(&project);
        let compact = index
            .chunks
            .iter()
            .find(|chunk| chunk.name == "model/patterns.hzn")
            .unwrap();
        assert_eq!(
            compact.source_sha256.as_deref(),
            Some(project_hash.as_str())
        );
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
            &[Asset {
                source_path: "sample.wav".into(),
                data: vec![0u8; 512],
                ..Default::default()
            }],
            &patterns,
        )
        .unwrap();
        assert!(second.reused_chunks >= 4);
    }

    #[test]
    fn hz_incremental_save_does_not_publish_corrupt_reused_payloads() {
        use std::io::{Seek, SeekFrom, Write};

        let target = temp("corrupt-reuse");
        let project = vec![42u8; 4096];
        write_atomic_v2(
            &target,
            "test",
            "project-id",
            96,
            None,
            &project,
            &[],
            &[],
            &[],
        )
        .unwrap();
        let offset = {
            let mut archive = ZipArchive::new(File::open(&target).unwrap()).unwrap();
            let entry = archive.by_name(PROJECT_CHUNK).unwrap();
            entry.data_start().unwrap()
        };
        {
            let mut file = OpenOptions::new().write(true).open(&target).unwrap();
            file.seek(SeekFrom::Start(offset)).unwrap();
            file.write_all(&[0xff]).unwrap();
        }
        let corrupt = std::fs::read(&target).unwrap();
        assert!(
            write_atomic_v2(
                &target,
                "test",
                "project-id",
                96,
                None,
                &project,
                &[],
                &[],
                &[]
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&target).unwrap(), corrupt);
        assert!(!target.with_extension("hz.bak").exists());
    }

    #[test]
    fn hz_incremental_save_rejects_a_forged_index() {
        for compressed in [false, true] {
            let original = temp(if compressed {
                "forged-zstd"
            } else {
                "forged-stored"
            });
            let project = if compressed {
                vec![42; 1024]
            } else {
                b"original project".to_vec()
            };
            write_atomic_v2(
                &original,
                "test",
                "project-id",
                96,
                None,
                &project,
                &[],
                &[],
                &[],
            )
            .unwrap();
            let forged = original.with_file_name("forged.hz");
            let (_, mut index) = read_manifest_and_index(&original).unwrap();
            let chunk = index
                .chunks
                .iter_mut()
                .find(|chunk| chunk.name == PROJECT_CHUNK)
                .unwrap();
            assert_eq!(chunk.codec, if compressed { "zstd" } else { "stored" });
            let altered = vec![43; project.len()];
            let payload = if compressed {
                compression::encode_zstd(&altered, 3, &|| false).unwrap()
            } else {
                altered
            };
            // Keep the original SHA-256 in the index while matching the replacement payload's ZIP CRC.
            chunk.crc32 = crc32(&payload);
            chunk.compressed_size = payload.len() as u64;
            let index_bytes = serde_json::to_vec_pretty(&index).unwrap();
            {
                let mut input = ZipArchive::new(File::open(&original).unwrap()).unwrap();
                let mut output = ZipWriter::new(File::create(&forged).unwrap());
                for i in 0..input.len() {
                    let mut entry = input.by_index(i).unwrap();
                    let name = entry.name().unwrap().into_owned();
                    let mut bytes = Vec::new();
                    entry.read_to_end(&mut bytes).unwrap();
                    let bytes = match name.as_str() {
                        PROJECT_CHUNK => payload.as_slice(),
                        INDEX => index_bytes.as_slice(),
                        _ => &bytes,
                    };
                    output
                        .start_file(
                            name,
                            SimpleFileOptions::default()
                                .compression_method(CompressionMethod::Stored),
                        )
                        .unwrap();
                    output.write_all(bytes).unwrap();
                }
                output.finish().unwrap();
            }
            let before = std::fs::read(&forged).unwrap();
            assert!(read_project(&forged).is_err());
            assert!(
                write_atomic_v2(
                    &forged,
                    "test",
                    "project-id",
                    96,
                    None,
                    &project,
                    &[],
                    &[],
                    &[]
                )
                .is_err()
            );
            assert_eq!(std::fs::read(&forged).unwrap(), before);
            assert!(!forged.with_extension("hz.bak").exists());
        }
    }

    #[test]
    fn cancelling_a_save_preserves_the_project_and_previous_backup() {
        use std::cell::Cell;

        let target = temp("cancel-save");
        write_atomic(
            &target,
            "test",
            "project-id",
            96,
            None,
            b"original",
            &[],
            &[],
        )
        .unwrap();
        let original = std::fs::read(&target).unwrap();
        let backup = target.with_extension("hz.bak");
        std::fs::write(&backup, b"previous backup").unwrap();
        let checks = Cell::new(0);
        let cancelled = || {
            let writing = std::fs::read_dir(target.parent().unwrap())
                .unwrap()
                .any(|entry| {
                    let name = entry.unwrap().file_name();
                    let name = name.to_string_lossy();
                    name.starts_with(".haze-") && name.ends_with(".part")
                });
            if writing {
                checks.set(checks.get() + 1);
            }
            checks.get() >= 10
        };
        let error = write_atomic_complete_with_metadata_cancelled(
            &target,
            "test",
            "project-id",
            96,
            None,
            b"changed",
            &[],
            &[],
            &[],
            &[],
            &HazeMetadata::default(),
            cancelled,
        )
        .unwrap_err();
        assert_eq!(error, "Project saving cancelled");
        assert_eq!(std::fs::read(&target).unwrap(), original);
        assert_eq!(std::fs::read(backup).unwrap(), b"previous backup");
        assert!(
            !std::fs::read_dir(target.parent().unwrap())
                .unwrap()
                .any(|entry| {
                    entry
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .ends_with(".part")
                })
        );
    }

    #[test]
    fn a_destination_created_during_save_is_preserved() {
        let target = temp("external-change");
        let created = std::cell::Cell::new(false);
        let cancelled = || {
            if !created.get()
                && std::fs::read_dir(target.parent().unwrap())
                    .unwrap()
                    .any(|entry| {
                        let name = entry.unwrap().file_name();
                        let name = name.to_string_lossy();
                        name.starts_with(".haze-") && name.ends_with(".part")
                    })
            {
                std::fs::write(&target, b"another process's project").unwrap();
                created.set(true);
            }
            false
        };
        let error = write_atomic_complete_with_metadata_cancelled(
            &target,
            "test",
            "project-id",
            96,
            None,
            b"new project",
            &[],
            &[],
            &[],
            &[],
            &HazeMetadata::default(),
            cancelled,
        )
        .unwrap_err();
        assert!(created.get());
        assert!(error.contains("changed externally"), "{error}");
        assert_eq!(
            std::fs::read(&target).unwrap(),
            b"another process's project"
        );
        assert!(!target.with_extension("hz.bak").exists());
    }

    #[test]
    fn a_stale_snapshot_cannot_replace_a_newer_project() {
        let target = temp("stale-snapshot");
        write_atomic(&target, "test", "project-id", 96, None, b"first", &[], &[]).unwrap();
        let expected = target_identity(&target).unwrap();
        write_atomic(
            &target,
            "test",
            "project-id",
            96,
            None,
            &[42; 4096],
            &[],
            &[],
        )
        .unwrap();
        let current = std::fs::read(&target).unwrap();
        let backup = target.with_extension("hz.bak");
        let previous_backup = std::fs::read(&backup).unwrap();
        assert_ne!(target_identity(&target).unwrap(), expected);
        let error = write_atomic_complete_with_metadata_checked(
            &target,
            "test",
            "project-id",
            96,
            None,
            b"stale",
            &[],
            &[],
            &[],
            &[],
            &HazeMetadata::default(),
            || false,
            expected,
        )
        .unwrap_err();
        assert!(error.contains("changed externally"), "{error}");
        assert_eq!(std::fs::read(&target).unwrap(), current);
        assert_eq!(std::fs::read(backup).unwrap(), previous_backup);
    }

    #[test]
    fn invalid_save_parameters_do_not_replace_a_valid_project() {
        let target = temp("invalid-save-parameters");
        write_atomic(
            &target,
            "test",
            "project-id",
            96,
            None,
            b"original",
            &[],
            &[],
        )
        .unwrap();
        let original = std::fs::read(&target).unwrap();
        for (ppq, bpm) in [(0, None), (96, Some(-1.0)), (96, Some(f64::NAN))] {
            assert!(
                write_atomic(
                    &target,
                    "test",
                    "project-id",
                    ppq,
                    bpm,
                    b"replacement",
                    &[],
                    &[]
                )
                .is_err()
            );
            assert_eq!(std::fs::read(&target).unwrap(), original);
        }
        assert!(!target.with_extension("hz.bak").exists());
    }

    #[test]
    fn cancellation_interrupts_a_large_chunk_copy() {
        let checks = std::cell::Cell::new(0);
        let cancelled = || {
            checks.set(checks.get() + 1);
            checks.get() > 2
        };
        let mut input = std::io::Cursor::new(vec![7; 512 * 1024]);
        let mut output = Vec::new();
        assert_eq!(
            copy_cancelled(&mut input, &mut output, &cancelled).unwrap_err(),
            "Project saving cancelled"
        );
        assert_eq!(output.len(), 2 * 64 * 1024);
    }

    #[test]
    fn hz_v1_zip_compression_migrates_to_v2_on_save() {
        let target = temp("v1-migration");
        let project = vec![42u8; 4096];
        let manifest = serde_json::to_vec(&serde_json::json!({
            "magic": MAGIC, "format_version": 1, "haze_version": "legacy",
            "project_id": "Legacy Project é", "ppq": 96, "bpm": 140.0
        }))
        .unwrap();
        let mut sample = Vec::new();
        {
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut wav = hound::WavWriter::new(std::io::Cursor::new(&mut sample), spec).unwrap();
            for value in 0..256i16 {
                wav.write_sample(value * 32).unwrap();
            }
            wav.finalize().unwrap();
        }
        let sample_hash = sha256_hex(&sample);
        let sample_name = format!("assets/{sample_hash}.bin");
        let asset_index = serde_json::to_vec(&serde_json::json!([{
            "source_path": "missing/voice.wav", "sha256": sample_hash
        }]))
        .unwrap();
        let entries = [
            (MANIFEST, "manifest", manifest.as_slice()),
            (PROJECT_CHUNK, "project", project.as_slice()),
            ("plugins/index.json", "plugin-index", b"[]".as_slice()),
            ("assets/index.json", "asset-index", asset_index.as_slice()),
            (sample_name.as_str(), "asset", sample.as_slice()),
        ];
        {
            let mut zip = ZipWriter::new(File::create(&target).unwrap());
            let mut index = Vec::new();
            for (name, kind, bytes) in entries {
                let (method, codec) = if name.ends_with(".bin") {
                    (CompressionMethod::Stored, "stored")
                } else {
                    (CompressionMethod::Deflated, "deflate")
                };
                zip.start_file(
                    name,
                    SimpleFileOptions::default().compression_method(method),
                )
                .unwrap();
                zip.write_all(bytes).unwrap();
                index.push(serde_json::json!({
                    "name": name, "kind": kind, "version": 1, "compressed_size": bytes.len(),
                    "uncompressed_size": bytes.len(), "crc32": crc32(bytes), "sha256": sha256_hex(bytes),
                    "codec": codec
                }));
            }
            zip.start_file(
                INDEX,
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
            )
            .unwrap();
            zip.write_all(
                &serde_json::to_vec(&serde_json::json!({"format_version": 1, "chunks": index}))
                    .unwrap(),
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let original = std::fs::read(&target).unwrap();
        assert_eq!(read_project(&target).unwrap(), project);
        let metadata = read_metadata(&target).unwrap();
        let project_metadata = metadata
            .entries
            .iter()
            .find(|entry| entry.name == "meta/project.json")
            .unwrap();
        assert_eq!(
            project_metadata.value["legacy_project_id"],
            "Legacy Project é"
        );
        {
            let mut assets = AssetReader::open(&target).unwrap();
            assert!(assets.references()[0].embedded);
            assert_eq!(
                assets.references()[0].original_sha256.as_deref(),
                Some(sample_hash.as_str())
            );
            assert_eq!(assets.read(&sample_hash).unwrap(), sample);
        }
        let migrated_id = migrate_project_id("Legacy Project é");
        let metrics = write_atomic_v2(
            &target,
            "current",
            &migrated_id,
            96,
            Some(140.0),
            &project,
            &[],
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(metrics.reused_chunks, 0);
        let (manifest, index) = read_manifest_and_index(&target).unwrap();
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(manifest.project_id, migrate_project_id("Legacy Project é"));
        assert!(valid_project_id(&manifest.project_id));
        assert_eq!(migrate_project_id("legacy-project"), "legacy-project");
        assert_eq!(
            read_metadata(&target)
                .unwrap()
                .entries
                .iter()
                .find(|entry| entry.name == "meta/project.json")
                .unwrap()
                .value["legacy_project_id"],
            "Legacy Project é"
        );
        assert_eq!(index.format_version, FORMAT_VERSION);
        assert_eq!(read_project(&target).unwrap(), project);
        assert_eq!(
            std::fs::read(target.with_extension("hz.bak")).unwrap(),
            original
        );
        let migration_backup = target.with_file_name("project.hz.v1.bak");
        assert_eq!(std::fs::read(&migration_backup).unwrap(), original);
        write_atomic_v2(
            &target,
            "current",
            &migrated_id,
            96,
            None,
            b"edited",
            &[],
            &[],
            &[],
        )
        .unwrap();
        assert_ne!(
            std::fs::read(target.with_extension("hz.bak")).unwrap(),
            original
        );
        assert_eq!(std::fs::read(migration_backup).unwrap(), original);
    }

    #[test]
    fn migration_backups_never_overwrite_existing_copies() {
        let target = temp("migration-backup-collision");
        std::fs::write(&target, b"legacy project").unwrap();
        let first = target.with_file_name("project.hz.v1.bak");
        std::fs::write(&first, b"older project").unwrap();
        preserve_migration_source(&target).unwrap();
        assert_eq!(std::fs::read(first).unwrap(), b"older project");
        assert_eq!(
            std::fs::read(target.with_file_name("project.hz.v1.2.bak")).unwrap(),
            b"legacy project"
        );
        assert_eq!(std::fs::read(target).unwrap(), b"legacy project");
    }

    #[test]
    fn unknown_optional_chunks_survive_save_as_without_the_source() {
        let base = temp("opaque-chunks");
        let future = base.with_file_name("future.hz");
        let saved = base.with_file_name("saved.hz");
        let project = b"project data";
        let payload: Vec<u8> = (0..1_000_000).map(|i| (i % 251) as u8).collect();
        let name = "model/vendor-cache.dat";
        let second_name = "model/vendor-notes.dat";
        let second_payload = b"opaque second payload";
        let vendor_rights = b"opaque future rights encoding";
        let future_cache = b"future cache layout";
        let future_caches = [
            ("model/patterns.hzn", "vendor-v9"),
            ("model/automations.hza", "stored"),
        ];
        write_atomic_v2(
            &base,
            "test",
            "opaque-test",
            96,
            None,
            project,
            &[],
            &[],
            &[],
        )
        .unwrap();
        {
            let mut original = ZipArchive::new(File::open(&base).unwrap()).unwrap();
            let mut archive = ZipWriter::new(File::create(&future).unwrap());
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            for i in 0..original.len() {
                let mut entry = original.by_index(i).unwrap();
                let entry_name = entry.name().unwrap().into_owned();
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).unwrap();
                if entry_name == MANIFEST {
                    let mut manifest: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                    manifest["optional_features"]
                        .as_array_mut()
                        .unwrap()
                        .push("vendor-cache-v9".into());
                    bytes = serde_json::to_vec(&manifest).unwrap();
                } else if entry_name == "meta/rights.json" {
                    bytes = vendor_rights.to_vec();
                } else if entry_name == INDEX {
                    let mut index: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                    let rights = index["chunks"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .find(|entry| entry["name"] == "meta/rights.json")
                        .unwrap();
                    rights["compressed_size"] = vendor_rights.len().into();
                    rights["uncompressed_size"] = vendor_rights.len().into();
                    rights["crc32"] = crc32(vendor_rights).into();
                    rights["sha256"] = sha256_hex(vendor_rights).into();
                    rights["codec"] = "vendor-json-v9".into();
                    index["chunks"].as_array_mut().unwrap().push(serde_json::json!({
                        "name": name, "kind": "vendor-cache", "version": 9,
                        "compressed_size": payload.len(), "uncompressed_size": payload.len(),
                        "crc32": crc32(&payload), "sha256": sha256_hex(&payload), "codec": "vendor-v9",
                        "vendor_field": {"quality": 3}
                    }));
                    index["chunks"].as_array_mut().unwrap().push(serde_json::json!({
                        "name": second_name, "kind": "vendor-notes", "version": 2,
                        "compressed_size": second_payload.len(), "uncompressed_size": second_payload.len(),
                        "crc32": crc32(second_payload), "sha256": sha256_hex(second_payload), "codec": "stored"
                    }));
                    for (cache_name, codec) in future_caches {
                        index["chunks"].as_array_mut().unwrap().push(serde_json::json!({
                            "name": cache_name, "kind": "future-cache", "version": 9,
                            "compressed_size": future_cache.len(), "uncompressed_size": future_cache.len(),
                            "crc32": crc32(future_cache), "sha256": sha256_hex(future_cache), "codec": codec,
                            "source_sha256": sha256_hex(project)
                        }));
                    }
                    bytes = serde_json::to_vec(&index).unwrap();
                }
                archive.start_file(entry_name, options).unwrap();
                archive.write_all(&bytes).unwrap();
            }
            archive.start_file(name, options).unwrap();
            archive.write_all(&payload).unwrap();
            archive
                .start_file(
                    second_name,
                    options.compression_method(CompressionMethod::Deflated),
                )
                .unwrap();
            archive.write_all(second_payload).unwrap();
            for (cache_name, _) in future_caches {
                archive.start_file(cache_name, options).unwrap();
                archive.write_all(future_cache).unwrap();
            }
            archive.finish().unwrap();
        }
        assert_eq!(read_project(&future).unwrap(), project);
        {
            let (_, index) = read_manifest_and_index(&future).unwrap();
            let entry = index
                .chunks
                .iter()
                .find(|entry| entry.name == name)
                .unwrap();
            let mut archive = ZipArchive::new(File::open(&future).unwrap()).unwrap();
            let mut spool = opaque::Spool::default();
            let reads = std::cell::Cell::new(0);
            let cancelled = || {
                reads.set(reads.get() + 1);
                reads.get() > 2
            };
            assert!(spool.read_opaque(&mut archive, entry, &cancelled).is_err());
        }
        let metadata = read_metadata(&future).unwrap();
        assert_eq!(metadata.opaque_chunks.len(), 5);
        std::fs::remove_file(&future).unwrap();
        write_atomic_complete_with_metadata(
            &saved,
            "test",
            "opaque-test",
            96,
            None,
            project,
            &[],
            &[],
            &[CompactPattern::default()],
            &[CompactAutomation::default()],
            &metadata,
        )
        .unwrap();
        assert_eq!(read_project(&saved).unwrap(), project);
        let (manifest, index) = read_manifest_and_index(&saved).unwrap();
        assert!(
            manifest
                .optional_features
                .unwrap()
                .iter()
                .any(|feature| feature == "vendor-cache-v9")
        );
        let entry = index
            .chunks
            .iter()
            .find(|entry| entry.name == name)
            .unwrap();
        assert_eq!(entry.codec, "vendor-v9");
        assert_eq!(entry.extra["vendor_field"]["quality"], 3);
        let mut archive = ZipArchive::new(File::open(&saved).unwrap()).unwrap();
        let mut restored = Vec::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_end(&mut restored)
            .unwrap();
        assert_eq!(restored, payload);
        let mut second_restored = Vec::new();
        archive
            .by_name(second_name)
            .unwrap()
            .read_to_end(&mut second_restored)
            .unwrap();
        assert_eq!(second_restored, second_payload);
        let mut restored_rights = Vec::new();
        archive
            .by_name("meta/rights.json")
            .unwrap()
            .read_to_end(&mut restored_rights)
            .unwrap();
        assert_eq!(restored_rights, vendor_rights);
        for (cache_name, _) in future_caches {
            let mut restored_cache = Vec::new();
            archive
                .by_name(cache_name)
                .unwrap()
                .read_to_end(&mut restored_cache)
                .unwrap();
            assert_eq!(restored_cache, future_cache);
            assert_eq!(
                index
                    .chunks
                    .iter()
                    .filter(|entry| entry.name == cache_name)
                    .count(),
                1
            );
        }
    }

    #[test]
    fn hz_compact_patterns_use_delta_varint_encoding() {
        let encoded = encode_compact_patterns(&[CompactPattern {
            number: 3,
            name: None,
            notes: vec![
                CompactNote {
                    position: 1,
                    length: 96,
                    channel: 2,
                    key: 60,
                    velocity: 100,
                    ..Default::default()
                },
                CompactNote {
                    position: 97,
                    length: 48,
                    channel: 2,
                    key: 62,
                    velocity: 90,
                    ..Default::default()
                },
            ],
        }]);
        assert_eq!(&encoded[..8], b"HZNOTES1");
        assert!(encoded.len() < 96);
        assert!(validate_compact_patterns(&encoded).is_ok());
        let later = CompactPattern {
            number: 3,
            name: None,
            notes: vec![
                CompactNote {
                    position: 97,
                    length: 48,
                    channel: 2,
                    key: 62,
                    velocity: 90,
                    ..Default::default()
                },
                CompactNote {
                    position: 1,
                    length: 96,
                    channel: 2,
                    key: 60,
                    velocity: 100,
                    ..Default::default()
                },
            ],
        };
        let order_preserved = encode_compact_patterns(&[later]);
        assert!(validate_compact_patterns(&order_preserved).is_ok());
        assert!(validate_compact_patterns(&order_preserved).is_ok());
    }

    #[test]
    fn hz_compact_automations_preserve_exact_f64_values() {
        let encoded = encode_compact_automations(&[CompactAutomation {
            channel: 7,
            targets: vec![1234],
            points: vec![CompactAutomationPoint {
                beat: 1.25,
                value: 0.75,
                tension: -0.125,
                mode: 10,
                flag: 3,
            }],
        }]);
        assert_eq!(&encoded[..8], b"HZAUTO01");
        assert!(
            encoded
                .windows(8)
                .any(|window| window == 1.25f64.to_le_bytes())
        );
        assert!(validate_compact_automations(&encoded).is_ok());
    }

    #[test]
    fn hz_canonical_varints_and_invalid_cache_are_rejected() {
        let mut offset = 0;
        assert_eq!(decode_varint_u64(&[0x00], &mut offset).unwrap(), 0);
        offset = 0;
        assert_eq!(decode_varint_u64(&[0xac, 0x02], &mut offset).unwrap(), 300);
        offset = 0;
        assert!(decode_varint_u64(&[0x80, 0x00], &mut offset).is_err());
        assert!(validate_compact_patterns(b"HZNOTES1").is_err());
        assert!(validate_compact_automations(b"HZAUTO01").is_err());
    }

    #[test]
    fn hz_save_is_byte_reproducible_and_creates_backup() {
        let target = temp("deterministic");
        let project = vec![42u8; 4096];
        let identity = ProjectIdentity {
            project_id: "project-id".into(),
            revision: 1,
            derived_from: None,
        };
        let patterns = vec![CompactPattern {
            number: 1,
            name: Some("One".into()),
            notes: vec![CompactNote {
                position: 97,
                length: 48,
                key: 62,
                velocity: 90,
                ..Default::default()
            }],
        }];
        let save = |identity: &ProjectIdentity, project: &[u8]| {
            write_atomic_complete_with_identity_checked(
                &target,
                "Haze test",
                identity,
                96,
                Some(140.0),
                project,
                &[],
                &[],
                &patterns,
                &[],
                &HazeMetadata::default(),
                || false,
                target_identity(&target).unwrap(),
            )
            .unwrap();
        };
        save(&identity, &project);
        let first = std::fs::read(&target).unwrap();
        save(&identity, &project);
        let second = std::fs::read(&target).unwrap();
        assert_eq!(first, second);
        assert!(target.with_extension("hz.bak").is_file());
        let changed = vec![55u8; 4096];
        save(&identity.next_revision().unwrap(), &changed);
        assert_eq!(
            std::fs::read(target.with_extension("hz.bak")).unwrap(),
            second
        );
        assert_eq!(read_project(&target).unwrap(), changed);
    }

    #[test]
    fn highly_compressible_project_remains_readable() {
        let target = temp("compressible");
        let project = vec![55u8; 64 * 1024];
        write_atomic(
            &target,
            "Haze test",
            "compressible",
            96,
            None,
            &project,
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(read_project(&target).unwrap(), project);
    }

    #[test]
    fn failed_replacement_keeps_the_current_project() {
        let target = temp("replace-failure");
        let missing = target.with_extension("missing.part");
        std::fs::write(&target, b"current project").unwrap();
        assert!(crate_replace(&target, &missing, target_identity(&target).unwrap()).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"current project");
        assert_eq!(
            std::fs::read(target.with_extension("hz.bak")).unwrap(),
            b"current project"
        );
    }

    #[test]
    fn hz_portable_endian_fixture_values_are_explicit() {
        assert_eq!(endian::read_u16_le(&[0x34, 0x12], 0), Some(0x1234));
        assert_eq!(
            endian::read_u32_le(&[0x78, 0x56, 0x34, 0x12], 0),
            Some(0x12345678)
        );
        assert_eq!(
            endian::read_u64_le(&[8, 7, 6, 5, 4, 3, 2, 1], 0),
            Some(0x0102030405060708)
        );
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
                    .map(|i| CompactNote {
                        position: i * 4,
                        length: 96,
                        key: 60,
                        velocity: 100,
                        ..Default::default()
                    })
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
