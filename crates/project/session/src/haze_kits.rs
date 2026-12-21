// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The installed Haze Kits Essentials index. Samples are opened only when requested.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

pub const CATEGORIES: [&str; 12] = [
    "Kicks",
    "Snares",
    "Claps",
    "Hi-hats",
    "Percussion",
    "808s",
    "Bass",
    "Keys",
    "Synths",
    "Instruments",
    "FX",
    "Textures",
];
const PREFIX: &str = "haze-kit:";

#[derive(Clone, serde::Deserialize)]
pub struct Sample {
    pub id: String,
    pub name: String,
    pub category: String,
    pub path: String,
}

#[derive(serde::Deserialize)]
struct Manifest {
    version: u32,
    samples: Vec<Sample>,
}

struct Kit {
    root: PathBuf,
    samples: Vec<Sample>,
    ids: HashMap<String, usize>,
    paths: HashMap<PathBuf, usize>,
}

impl Kit {
    fn read(root: &Path) -> Option<Self> {
        let root = root.canonicalize().ok()?;
        let file = root.join("manifest.json");
        if file.metadata().ok()?.len() > 16 << 20 {
            return None;
        }
        let manifest: Manifest = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        if manifest.version != 1 || manifest.samples.len() > 11_000 {
            return None;
        }
        let (mut ids, mut paths) = (HashMap::new(), HashMap::new());
        for (i, sample) in manifest.samples.iter().enumerate() {
            let path = Path::new(&sample.path);
            let components: Vec<_> = path.components().collect();
            let [Component::Normal(category), Component::Normal(name)] = components.as_slice() else { return None };
            let prefix = format!("{}-", sample.category.to_ascii_lowercase().replace(' ', "-"));
            let number = sample.id.strip_prefix(&prefix)?;
            if !CATEGORIES.contains(&sample.category.as_str())
                || *category != sample.category.as_str()
                || sample.path.contains(['\\', ':'])
                || !name.to_string_lossy().ends_with(".wav")
                || number.len() != 3
                || !number.bytes().all(|b| b.is_ascii_digit())
                || number == "000"
                || ids.insert(sample.id.clone(), i).is_some()
                || paths.insert(path.to_owned(), i).is_some()
            {
                return None;
            }
        }
        Some(Self { root, samples: manifest.samples, ids, paths })
    }

    fn resolve(&self, id: &str) -> Option<PathBuf> {
        let sample = &self.samples[*self.ids.get(id)?];
        let path = self.root.join(&sample.path).canonicalize().ok()?;
        (path.starts_with(&self.root) && path.is_file()).then_some(path)
    }

    fn reference(&self, path: &str) -> Option<String> {
        let path = Path::new(path).canonicalize().ok()?;
        let relative = path.strip_prefix(&self.root).ok()?;
        let sample = &self.samples[*self.paths.get(relative)?];
        Some(format!("{PREFIX}{}", sample.id))
    }
}

fn kit() -> Option<&'static Kit> {
    static KIT: OnceLock<Option<Kit>> = OnceLock::new();
    KIT.get_or_init(|| {
        let installed = paths::bundled_resources().map(|p| p.join("haze-kits/essentials"));
        let development = cfg!(debug_assertions)
            .then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/haze-kits/essentials"));
        installed.into_iter().chain(development).find_map(|p| Kit::read(&p))
    })
    .as_ref()
}

pub fn root() -> Option<&'static Path> {
    Some(&kit()?.root)
}

pub fn samples() -> &'static [Sample] {
    kit().map_or(&[], |k| &k.samples)
}

pub fn sample_path(sample: &Sample) -> Option<PathBuf> {
    kit()?.resolve(&sample.id)
}

pub fn resolve(reference: &str) -> Option<PathBuf> {
    let id = reference.strip_prefix(PREFIX)?;
    kit()?.resolve(id)
}

/// Convert a selected kit file to a portable project identity. Other paths remain unchanged.
pub fn reference(path: &str) -> String {
    kit().and_then(|kit| kit.reference(path)).unwrap_or_else(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_paths_and_resolves_by_identity_after_rename() {
        let root = std::env::temp_dir().join(format!("haze-kit-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Kicks")).unwrap();
        std::fs::write(root.join("Kicks/New kick [001].wav"), b"audio").unwrap();
        let manifest = |path: &str| {
            serde_json::json!({"version": 1, "samples": [
                {"id": "kicks-001", "name": "New kick", "category": "Kicks", "path": path}
            ]})
        };
        std::fs::write(root.join("manifest.json"), manifest("Kicks/New kick [001].wav").to_string()).unwrap();
        let kit = Kit::read(&root).unwrap();
        let resolved = kit.resolve("kicks-001").unwrap();
        assert!(resolved.ends_with("Kicks/New kick [001].wav"));
        assert_eq!(kit.reference(resolved.to_str().unwrap()).as_deref(), Some("haze-kit:kicks-001"));
        assert!(kit.resolve("../kicks-001").is_none());
        std::fs::rename(&resolved, root.join("Kicks/Another name [001].wav")).unwrap();
        std::fs::write(root.join("manifest.json"), manifest("Kicks/Another name [001].wav").to_string()).unwrap();
        assert!(Kit::read(&root).unwrap().resolve("kicks-001").unwrap().ends_with("Another name [001].wav"));
        std::fs::write(root.join("manifest.json"), manifest("../outside.wav").to_string()).unwrap();
        assert!(Kit::read(&root).is_none());
        std::fs::write(root.join("manifest.json"), manifest("Kicks/../outside.wav").to_string()).unwrap();
        assert!(Kit::read(&root).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}
