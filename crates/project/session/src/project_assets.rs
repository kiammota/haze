// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Restores HZ's embedded samples when their original files are unavailable or have changed.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn relative_to_project(project: &Path, path: &str) -> Option<PathBuf> {
    let relative = Path::new(path);
    if relative.as_os_str().is_empty()
        || !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    Some(project.parent()?.join(relative))
}

fn extension(asset: &hz::EmbeddedAsset, source: &str) -> String {
    if asset.codec.as_deref() == Some("flac") {
        return "flac".into();
    }
    let name = asset
        .portable_name
        .as_deref()
        .unwrap_or_else(|| basename(source));
    name.rsplit_once('.')
        .map(|(_, ext)| ext)
        .filter(|ext| {
            (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .map_or_else(|| "raw".into(), |ext| ext.to_ascii_lowercase())
}

/// Indexes paths once. An ambiguous path remains present with no match, so it cannot
/// accidentally fall back to a portable name. Repeated references to the same hash are safe.
struct ReferenceIndex<'a> {
    exact: HashMap<&'a str, Option<&'a hz::EmbeddedAsset>>,
    portable: HashMap<&'a str, Option<&'a hz::EmbeddedAsset>>,
}

impl<'a> ReferenceIndex<'a> {
    fn new(assets: &'a [hz::EmbeddedAsset]) -> Self {
        fn insert<'a>(
            map: &mut HashMap<&'a str, Option<&'a hz::EmbeddedAsset>>,
            name: &'a str,
            asset: &'a hz::EmbeddedAsset,
        ) {
            map.entry(name)
                .and_modify(|entry| {
                    if entry.is_some_and(|first| first.sha256 != asset.sha256) {
                        *entry = None;
                    }
                })
                .or_insert(Some(asset));
        }
        let mut index = Self {
            exact: HashMap::new(),
            portable: HashMap::new(),
        };
        for asset in assets {
            for path in [asset.source_path.as_deref(), asset.relative_path.as_deref()]
                .into_iter()
                .flatten()
            {
                insert(&mut index.exact, path, asset);
            }
            if asset.source_path.is_none()
                && let Some(name) = asset.portable_name.as_deref()
            {
                insert(&mut index.portable, name, asset);
            }
        }
        index
    }

    fn get(&self, source: &str) -> Option<&'a hz::EmbeddedAsset> {
        self.exact
            .get(source)
            .or_else(|| self.portable.get(basename(source)))
            .copied()
            .flatten()
    }
}

fn file_matches(
    path: &Path,
    hash: Option<&str>,
    cancelled: &impl Fn() -> bool,
) -> Result<bool, String> {
    if cancelled() {
        return Err("Project opening cancelled".into());
    }
    if !path.is_file() {
        return Ok(false);
    }
    match hash {
        Some(hash) => hz::asset_file_matches_cancelled(path, hash, cancelled)
            .map_err(|_| "Project opening cancelled".to_string()),
        None => Ok(true),
    }
}

/// Resolves samples before the session starts loading its audio graph. Cache filenames are content hashes, never
/// paths supplied by the archive. The original path is kept when its contents still match the saved asset.
pub(crate) fn restore(
    path: &Path,
    project: &mut model::Project,
    cache: &Path,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<hz::AssetProvenance>, String> {
    let mut reader = hz::AssetReader::open_cancelled(path, &cancelled)?;
    let assets = reader.references().to_vec();
    let references = ReferenceIndex::new(&assets);
    let mut resolved = HashMap::<String, String>::new();
    let mut provenance = Vec::new();
    let mut chunks = HashMap::new();
    for channel in &mut project.channels {
        if cancelled() {
            return Err("Project opening cancelled".into());
        }
        let Some(source) = channel
            .sample_path
            .as_deref()
            .filter(|source| !source.is_empty())
        else {
            continue;
        };
        if let Some(replacement) = resolved.get(source) {
            channel.sample_path = Some(replacement.clone());
            continue;
        }
        let Some(asset) = references.get(source) else {
            continue;
        };
        let (chunk, preservation_error) = if asset.embedded {
            chunks
                .entry(asset.sha256.clone())
                .or_insert_with(|| match reader.preserve(&asset.sha256, &cancelled) {
                    Ok(chunk) => (chunk, None),
                    Err(error) => (None, Some(error)),
                })
                .clone()
        } else {
            (None, None)
        };
        let original_hash = asset.original_sha256.as_deref();
        let source_file =
            crate::haze_kits::resolve(source).unwrap_or_else(|| PathBuf::from(source));
        let replacement = if file_matches(&source_file, original_hash, &cancelled)? {
            source.to_owned()
        } else if let Some(relative) =
            relative_to_project(path, asset.relative_path.as_deref().unwrap_or(source))
            && file_matches(&relative, original_hash, &cancelled)?
        {
            relative.to_string_lossy().into_owned()
        } else if asset.embedded
            && asset.sha256.len() == 64
            && asset
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            // Both path components are hashes. Distinct source paths stay distinct even when
            // their sample data is identical.
            let directory = cache.join(hz::asset_cache_key(source));
            let name = format!("{}.{}", asset.sha256, extension(asset, source));
            let destination = directory.join(name);
            if !file_matches(&destination, Some(&asset.sha256), &cancelled)? {
                let bytes = match reader.read_cancelled(&asset.sha256, &cancelled) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        if cancelled() {
                            return Err("Project opening cancelled".into());
                        }
                        hazelog::warn!("Could not restore embedded sample {source}: {error}");
                        resolved.insert(source.to_owned(), source.to_owned());
                        provenance.push(hz::AssetProvenance {
                            source_path: source.to_owned(),
                            runtime_path: source.to_owned(),
                            reference: asset.clone(),
                            chunk,
                            preservation_error,
                        });
                        continue;
                    }
                };
                if cancelled() {
                    return Err("Project opening cancelled".into());
                }
                if let Err(error) = std::fs::create_dir_all(&directory).and_then(|()| {
                    crate::replace_file::replace_cancelled(&destination, &bytes, &cancelled)
                }) {
                    if cancelled() {
                        return Err("Project opening cancelled".into());
                    }
                    hazelog::warn!("Could not restore embedded sample {source}: {error}");
                    resolved.insert(source.to_owned(), source.to_owned());
                    provenance.push(hz::AssetProvenance {
                        source_path: source.to_owned(),
                        runtime_path: source.to_owned(),
                        reference: asset.clone(),
                        chunk,
                        preservation_error,
                    });
                    continue;
                }
            }
            destination.to_string_lossy().into_owned()
        } else {
            source.to_owned()
        };
        provenance.push(hz::AssetProvenance {
            source_path: source.to_owned(),
            runtime_path: replacement.clone(),
            reference: asset.clone(),
            chunk,
            preservation_error,
        });
        resolved.insert(source.to_owned(), replacement.clone());
        channel.sample_path = Some(replacement);
    }
    Ok(provenance)
}

/// Replaces runtime paths with their original project identities and keeps only the index
/// entries still used by the project being saved.
pub(crate) fn for_save(project: &mut model::Project, metadata: &mut hz::HazeMetadata) {
    let mut used = std::collections::HashSet::new();
    {
        let mut by_path = HashMap::new();
        for (index, entry) in metadata.asset_provenance.iter().enumerate() {
            by_path.entry(entry.runtime_path.as_str()).or_insert(index);
        }
        for channel in &mut project.channels {
            let Some(path) = channel.sample_path.as_deref() else {
                continue;
            };
            if let Some(&index) = by_path.get(path) {
                used.insert(index);
                channel.sample_path = Some(metadata.asset_provenance[index].source_path.clone());
            }
        }
    }
    let mut index = 0;
    metadata.asset_provenance.retain(|_| {
        let keep = used.contains(&index);
        index += 1;
        keep
    });
}

/// Restored cache files contain the stored payload, which may be FLAC even when the original was WAV.
/// They are content addressed and must retain their original reference when saving.
pub(crate) fn cached(entry: &hz::AssetProvenance) -> bool {
    if entry.runtime_path == entry.source_path {
        return false;
    }
    let path = Path::new(&entry.runtime_path);
    path.file_stem()
        .is_some_and(|stem| stem == entry.reference.sha256.as_str())
        && path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name == hz::asset_cache_key(&entry.source_path).as_str())
}

/// Reuses the last saved payload when a newly embedded source disappears before the next save.
/// The caller supplies paths whose source files could not be opened and the previous
/// project path, including for Save As.
pub(crate) fn recover_missing_assets(
    previous: Option<&Path>,
    paths: &mut Vec<(String, PathBuf)>,
    metadata: &mut hz::HazeMetadata,
    cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    let Some(previous) = previous.filter(|path| path.is_file()) else {
        return Ok(());
    };
    if paths.is_empty() {
        return Ok(());
    }
    let mut reader = hz::AssetReader::open(previous).map_err(|error| {
        format!(
            "Could not recover assets from {}: {error}",
            previous.display()
        )
    })?;
    // Keep references independent of the reader while spooling payloads from it.
    let assets = reader.references().to_vec();
    let references = ReferenceIndex::new(&assets);
    let mut existing = HashMap::new();
    for (index, entry) in metadata.asset_provenance.iter().enumerate() {
        existing.entry(entry.source_path.clone()).or_insert(index);
    }
    let mut recovered = std::collections::HashSet::new();
    for (source, _) in paths.iter() {
        if cancelled() {
            return Err("Project saving cancelled".into());
        }
        let Some(asset) = references.get(source).cloned() else {
            continue;
        };
        let chunk = if asset.embedded {
            reader.preserve(&asset.sha256, cancelled)?
        } else {
            None
        };
        // A preceding save may have refreshed this asset while the session still holds
        // its opening provenance. Prefer the last committed payload when the source is gone.
        if let Some(&index) = existing.get(source) {
            let entry = &mut metadata.asset_provenance[index];
            entry.reference = asset;
            entry.chunk = chunk;
            entry.preservation_error = None;
        } else {
            existing.insert(source.clone(), metadata.asset_provenance.len());
            metadata.asset_provenance.push(hz::AssetProvenance {
                source_path: source.clone(),
                runtime_path: source.clone(),
                reference: asset,
                chunk,
                preservation_error: None,
            });
        }
        recovered.insert(source.clone());
    }
    paths.retain(|(source, _)| !recovered.contains(source));
    Ok(())
}

pub(crate) fn cache_dir() -> PathBuf {
    paths::user_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Project assets")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_index_preserves_exact_precedence_and_rejects_ambiguous_names() {
        fn asset(
            source: Option<&str>,
            relative: Option<&str>,
            portable: &str,
            hash: &str,
        ) -> hz::EmbeddedAsset {
            hz::EmbeddedAsset {
                source_path: source.map(str::to_owned),
                relative_path: relative.map(str::to_owned),
                portable_name: Some(portable.to_owned()),
                embedded: true,
                sha256: hash.to_owned(),
                original_sha256: None,
                codec: None,
                extra: Default::default(),
            }
        }
        let assets = vec![
            asset(Some("/a/kick.wav"), Some("shared.wav"), "kick.wav", "a"),
            asset(Some("/b/kick.wav"), Some("shared.wav"), "kick.wav", "b"),
            asset(Some("/alias.wav"), None, "alias.wav", "a"),
            asset(Some("/alias.wav"), None, "alias.wav", "a"),
            asset(None, None, "shared.wav", "c"),
            asset(None, None, "portable.wav", "d"),
            asset(None, None, "ambiguous.wav", "e"),
            asset(None, None, "ambiguous.wav", "f"),
        ];
        let index = ReferenceIndex::new(&assets);
        assert_eq!(index.get("/a/kick.wav").unwrap().sha256, "a");
        assert_eq!(index.get("/alias.wav").unwrap().sha256, "a");
        assert!(
            index.get("shared.wav").is_none(),
            "ambiguous exact paths must not fall back"
        );
        assert_eq!(index.get("/else/portable.wav").unwrap().sha256, "d");
        assert!(index.get("/else/ambiguous.wav").is_none());
        assert!(
            index.get("/else/kick.wav").is_none(),
            "private paths cannot match by basename"
        );
    }

    fn wave(frames: usize) -> Vec<u8> {
        let samples: Vec<i16> = (0..frames).map(|i| ((i % 97) as i16 - 48) * 400).collect();
        let data_len = (samples.len() * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&48_000u32.to_le_bytes());
        bytes.extend_from_slice(&96_000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        bytes
    }

    fn check_recovery(frames: usize) {
        let dir =
            std::env::temp_dir().join(format!("haze-hz-assets-{}-{frames}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("vocal.wav");
        let bytes = wave(frames);
        std::fs::write(&source, &bytes).unwrap();
        let expected = engine::sample::load(&source).unwrap();
        let raw = source.to_string_lossy().into_owned();
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&settings);
        project.channels[0].sample_path = Some(raw.clone());
        let mut file = flp::project::create(&project).unwrap();
        flp::project::apply(&project, &mut file).unwrap();
        let target = dir.join("project.hz");
        let asset = hz::Asset {
            source_path: raw.clone(),
            portable_name: Some("vocal.wav".into()),
            embedded: true,
            data: bytes,
            ..Default::default()
        };
        hz::write_atomic(
            &target,
            "test",
            "assets",
            project.ppq,
            project.tempo,
            &file.to_bytes().unwrap(),
            &[],
            &[asset],
        )
        .unwrap();

        let read = || {
            let bytes = hz::read_project(&target).unwrap();
            flp::project::load(&flp::FlpFile::parse(&bytes).unwrap()).unwrap()
        };
        let cache = dir.join("cache");
        let mut intact = read();
        restore(&target, &mut intact, &cache, || false).unwrap();
        assert_eq!(
            intact.channels[0].sample_path.as_deref(),
            Some(raw.as_str())
        );
        assert!(!cache.exists());

        std::fs::remove_file(&source).unwrap();
        let mut missing = read();
        let provenance = restore(&target, &mut missing, &cache, || false).unwrap();
        let recovered = PathBuf::from(missing.channels[0].sample_path.as_ref().unwrap());
        assert!(recovered.starts_with(&cache));
        assert_eq!(engine::sample::load(&recovered).unwrap(), expected);

        // Saving keeps the original project path and original indexed payload.
        let mut metadata = hz::HazeMetadata {
            asset_provenance: provenance,
            ..Default::default()
        };
        let mut saved = missing.clone();
        for_save(&mut saved, &mut metadata);
        assert_eq!(saved.channels[0].sample_path.as_deref(), Some(raw.as_str()));
        let mut saved_file = file.clone();
        flp::project::apply(&saved, &mut saved_file).unwrap();
        let copy = dir.join("copy.hz");
        hz::write_atomic_complete_with_metadata(
            &copy,
            "test",
            "copy",
            saved.ppq,
            saved.tempo,
            &saved_file.to_bytes().unwrap(),
            &[],
            &[],
            &[],
            &[],
            &metadata,
        )
        .unwrap();
        let mut reader = hz::AssetReader::open(&copy).unwrap();
        assert_eq!(
            reader.references()[0].source_path.as_deref(),
            Some(raw.as_str())
        );
        let hash = reader.references()[0].sha256.clone();
        assert!(!reader.read(&hash).unwrap().is_empty());

        // An index whose embedded payload is missing remains readable and can be saved.
        metadata.asset_provenance[0].chunk = None;
        let broken = dir.join("missing-payload.hz");
        hz::write_atomic_complete_with_metadata(
            &broken,
            "test",
            "broken",
            saved.ppq,
            saved.tempo,
            &saved_file.to_bytes().unwrap(),
            &[],
            &[],
            &[],
            &[],
            &metadata,
        )
        .unwrap();
        let mut unresolved = read_project(&broken);
        let unresolved_provenance =
            restore(&broken, &mut unresolved, &dir.join("empty-cache"), || false).unwrap();
        assert_eq!(
            unresolved.channels[0].sample_path.as_deref(),
            Some(raw.as_str())
        );
        assert!(unresolved_provenance[0].chunk.is_none());

        // A damaged cache or a changed original cannot silently change the project's sound.
        std::fs::write(&recovered, b"damaged").unwrap();
        std::fs::write(&source, b"different source").unwrap();
        let mut changed = read();
        restore(&target, &mut changed, &cache, || false).unwrap();
        assert_eq!(
            changed.channels[0].sample_path,
            missing.channels[0].sample_path
        );
        assert_eq!(engine::sample::load(&recovered).unwrap(), expected);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn read_project(path: &Path) -> model::Project {
        let bytes = hz::read_project(path).unwrap();
        flp::project::load(&flp::FlpFile::parse(&bytes).unwrap()).unwrap()
    }

    #[test]
    fn later_save_recovers_a_newly_embedded_source_without_reopening() {
        let dir =
            std::env::temp_dir().join(format!("haze-hz-repeat-save-assets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("voice.wav");
        let target = dir.join("project.hz");
        let copy = dir.join("copy.hz");
        let data = b"original sample data";
        std::fs::write(&source, data).unwrap();
        let raw = source.to_string_lossy().into_owned();
        let asset = hz::Asset {
            source_path: raw.clone(),
            private_source_path: Some(raw.clone()),
            data: data.to_vec(),
            embedded: true,
            ..Default::default()
        };
        hz::write_atomic(
            &target,
            "test",
            "project",
            96,
            None,
            b"project",
            &[],
            &[asset],
        )
        .unwrap();
        std::fs::remove_file(&source).unwrap();

        let mut paths = vec![(raw.clone(), source)];
        let mut metadata = hz::HazeMetadata::default();
        recover_missing_assets(Some(&target), &mut paths, &mut metadata, &|| false).unwrap();
        assert!(paths.is_empty());
        hz::write_atomic_complete_with_metadata(
            &copy,
            "test",
            "copy",
            96,
            None,
            b"edited project",
            &[],
            &[],
            &[],
            &[],
            &metadata,
        )
        .unwrap();
        let mut reader = hz::AssetReader::open(&copy).unwrap();
        assert_eq!(
            reader.references()[0].source_path.as_deref(),
            Some(raw.as_str())
        );
        let hash = reader.references()[0].sha256.clone();
        assert_eq!(reader.read(&hash).unwrap(), data.to_vec());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn embedded_sample_is_recovered_and_plays_after_source_disappears() {
        // Exercise a short stream, complete blocks and a partial final block.
        for frames in [2048, 8192, 10_000] {
            check_recovery(frames);
        }
    }

    #[test]
    fn relative_paths_cannot_escape_the_project_folder() {
        let project = Path::new("project/song.hz");
        assert_eq!(
            relative_to_project(project, "samples/voice.wav"),
            Some(PathBuf::from("project/samples/voice.wav"))
        );
        assert!(relative_to_project(project, "../voice.wav").is_none());
        assert!(relative_to_project(project, "/voice.wav").is_none());
    }
}
