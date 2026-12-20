// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reads embedded project assets using the same indexed integrity checks as the project chunk.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::{ChunkEntry, MAX_CHUNK_BYTES, limits, read_chunk_limited, read_manifest_and_index};

/// A reference from the asset index. Older containers can omit optional fields.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EmbeddedAsset {
    pub source_path: Option<String>,
    pub portable_name: Option<String>,
    pub relative_path: Option<String>,
    #[serde(default)]
    pub embedded: bool,
    pub sha256: String,
    pub original_sha256: Option<String>,
    pub codec: Option<String>,
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, serde_json::Value>,
}

/// The original index entry and payload retained while a project is open.
#[derive(Clone, Debug)]
pub struct AssetProvenance {
    pub source_path: String,
    pub runtime_path: String,
    pub reference: EmbeddedAsset,
    pub chunk: Option<crate::OpaqueChunk>,
    pub preservation_error: Option<String>,
}

/// Stable, path-safe key for keeping distinct project paths separate in the sample cache.
pub fn asset_cache_key(source: &str) -> String {
    crate::checksum::sha256_hex(source.as_bytes())
}

/// Keeps a single archive open while recovering selected assets.
pub struct AssetReader {
    zip: ZipArchive<File>,
    chunks: HashMap<String, ChunkEntry>,
    references: Vec<EmbeddedAsset>,
    spool: crate::opaque::Spool,
}

impl AssetReader {
    pub fn open(path: &Path) -> Result<Self, String> {
        let (manifest, index) = read_manifest_and_index(path)?;
        let file = File::open(path).map_err(|error| error.to_string())?;
        let mut zip = ZipArchive::new(file).map_err(|error| error.to_string())?;
        let mut references = if let Some(entry) = index.chunks.iter().find(|entry| entry.name == "assets/index.json") {
            let bytes = read_chunk_limited(&mut zip, entry, MAX_CHUNK_BYTES)?;
            serde_json::from_slice::<Vec<EmbeddedAsset>>(&bytes)
                .map_err(|error| format!("invalid HZ asset index: {error}"))?
        } else {
            Vec::new()
        };
        if references.len() > limits::LIMITS.max_assets {
            return Err("HZ contains too many asset references".into());
        }
        if manifest.format_version == 1 {
            // V1 always embedded the original bytes and stored only source_path and sha256.
            for reference in &mut references {
                reference.embedded = true;
                reference.original_sha256.get_or_insert_with(|| reference.sha256.clone());
            }
        }
        let mut chunks = HashMap::new();
        for entry in index.chunks.into_iter().filter(|entry| entry.kind == "asset") {
            let Some(hash) = entry.sha256.as_deref() else { continue };
            // The entry name uses the original sample hash. Its indexed hash describes the stored
            // payload, which can differ when a PCM WAV has been losslessly converted to FLAC.
            let valid_name = entry.name.strip_prefix("assets/").and_then(|name| name.split_once('.')).is_some_and(
                |(original, extension)| valid_hash(original) && matches!(extension, "flac" | "wav" | "raw" | "bin"),
            );
            if valid_hash(hash) && valid_name {
                chunks.insert(hash.to_owned(), entry);
            }
        }
        Ok(Self { zip, chunks, references, spool: Default::default() })
    }

    pub fn references(&self) -> &[EmbeddedAsset] {
        &self.references
    }

    /// Reads and verifies a referenced payload before it is written to the local cache.
    pub fn read(&mut self, hash: &str) -> Result<Vec<u8>, String> {
        if !valid_hash(hash) {
            return Err("invalid HZ asset hash".into());
        }
        let entry = self.chunks.get(hash).ok_or_else(|| format!("missing HZ asset {hash}"))?;
        read_chunk_limited(&mut self.zip, entry, MAX_CHUNK_BYTES)
    }

    /// Retains the indexed payload, including damaged bytes, for a later save.
    pub fn preserve(
        &mut self,
        hash: &str,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Option<crate::OpaqueChunk>, String> {
        let Some(entry) = self.chunks.get(hash) else { return Ok(None) };
        self.spool.read_asset(&mut self.zip, entry, cancelled).map(Some)
    }
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

/// Checks a cached file without loading the entire sample into memory.
pub fn asset_file_matches(path: &Path, hash: &str) -> bool {
    if !valid_hash(hash) {
        return false;
    }
    let Ok(mut file) = File::open(path) else { return false };
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                size += count as u64;
                if size > MAX_CHUNK_BYTES {
                    return false;
                }
                digest.update(&buffer[..count]);
            }
            Err(_) => return false,
        }
    }
    format!("{:x}", digest.finalize()) == hash
}
