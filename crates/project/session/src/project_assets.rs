// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

//! Restores HZ's embedded samples when their original files are unavailable or have changed.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn relative_to_project(project: &Path, path: &str) -> Option<PathBuf> {
    let relative = Path::new(path);
    if relative.as_os_str().is_empty() || !relative.components().all(|part| matches!(part, Component::Normal(_))) {
        return None;
    }
    Some(project.parent()?.join(relative))
}

fn extension(asset: &hz::EmbeddedAsset, source: &str) -> String {
    if asset.codec.as_deref() == Some("flac") {
        return "flac".into();
    }
    let name = asset.portable_name.as_deref().unwrap_or_else(|| basename(source));
    name.rsplit_once('.')
        .map(|(_, ext)| ext)
        .filter(|ext| (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map_or_else(|| "raw".into(), |ext| ext.to_ascii_lowercase())
}

fn reference<'a>(assets: &'a [hz::EmbeddedAsset], source: &str) -> Option<&'a hz::EmbeddedAsset> {
    // Repeated references to the same payload are common when channels share a sample.
    let unique = |matches: Vec<&'a hz::EmbeddedAsset>| {
        let first = *matches.first()?;
        matches.iter().all(|asset| asset.sha256 == first.sha256).then_some(first)
    };
    let exact: Vec<_> = assets
        .iter()
        .filter(|asset| asset.source_path.as_deref() == Some(source) || asset.relative_path.as_deref() == Some(source))
        .collect();
    if !exact.is_empty() {
        return unique(exact);
    }
    // Portable profiles may omit the private path. Only match an unambiguous basename.
    unique(
        assets
            .iter()
            .filter(|asset| asset.source_path.is_none() && asset.portable_name.as_deref() == Some(basename(source)))
            .collect(),
    )
}

/// Resolves samples before the session starts loading its audio graph. Cache filenames are content hashes, never
/// paths supplied by the archive. The original path is kept when its contents still match the saved asset.
pub(crate) fn restore(
    path: &Path,
    project: &mut model::Project,
    cache: &Path,
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    let mut reader = hz::AssetReader::open(path)?;
    let assets = reader.references().to_vec();
    let mut resolved = HashMap::<String, String>::new();
    for channel in &mut project.channels {
        if cancelled() {
            return Err("Project opening cancelled".into());
        }
        let Some(source) = channel.sample_path.as_deref().filter(|source| !source.is_empty()) else { continue };
        if let Some(replacement) = resolved.get(source) {
            channel.sample_path = Some(replacement.clone());
            continue;
        }
        let Some(asset) = reference(&assets, source) else { continue };
        let original_hash = asset.original_sha256.as_deref();
        let exists = |candidate: &Path| {
            candidate.is_file() && original_hash.is_none_or(|hash| hz::asset_file_matches(candidate, hash))
        };
        let replacement = if exists(Path::new(source)) {
            source.to_owned()
        } else if let Some(relative) = relative_to_project(path, asset.relative_path.as_deref().unwrap_or(source))
            .filter(|candidate| exists(candidate))
        {
            relative.to_string_lossy().into_owned()
        } else if asset.embedded {
            // Reading verifies the hash before any archive-controlled value can become a cache path.
            let name = format!("{}.{}", asset.sha256, extension(asset, source));
            let destination = cache.join(name);
            if !hz::asset_file_matches(&destination, &asset.sha256) {
                let bytes = reader.read(&asset.sha256)?;
                if cancelled() {
                    return Err("Project opening cancelled".into());
                }
                std::fs::create_dir_all(cache).map_err(|error| format!("Could not create sample cache: {error}"))?;
                crate::replace_file::replace(&destination, &bytes)
                    .map_err(|error| format!("Could not restore embedded sample: {error}"))?;
            }
            destination.to_string_lossy().into_owned()
        } else {
            continue;
        };
        resolved.insert(source.to_owned(), replacement.clone());
        channel.sample_path = Some(replacement);
    }
    Ok(())
}

pub(crate) fn cache_dir() -> PathBuf {
    paths::user_dir().unwrap_or_else(std::env::temp_dir).join("Project assets")
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let dir = std::env::temp_dir().join(format!("haze-hz-assets-{}-{frames}", std::process::id()));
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
        assert_eq!(intact.channels[0].sample_path.as_deref(), Some(raw.as_str()));
        assert!(!cache.exists());

        std::fs::remove_file(&source).unwrap();
        let mut missing = read();
        restore(&target, &mut missing, &cache, || false).unwrap();
        let recovered = PathBuf::from(missing.channels[0].sample_path.as_ref().unwrap());
        assert!(recovered.starts_with(&cache));
        assert_eq!(engine::sample::load(&recovered).unwrap(), expected);

        // A damaged cache or a changed original cannot silently change the project's sound.
        std::fs::write(&recovered, b"damaged").unwrap();
        std::fs::write(&source, b"different source").unwrap();
        let mut changed = read();
        restore(&target, &mut changed, &cache, || false).unwrap();
        assert_eq!(changed.channels[0].sample_path, missing.channels[0].sample_path);
        assert_eq!(engine::sample::load(&recovered).unwrap(), expected);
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
        assert_eq!(relative_to_project(project, "samples/voice.wav"), Some(PathBuf::from("project/samples/voice.wav")));
        assert!(relative_to_project(project, "../voice.wav").is_none());
        assert!(relative_to_project(project, "/voice.wav").is_none());
    }
}
