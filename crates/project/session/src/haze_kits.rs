// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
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
/// Logical browser categories can differ from the immutable on-disk folders.
pub const BROWSE_CATEGORIES: [&str; 14] = [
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
    "Vocals",
    "Loops",
];
const PREFIX: &str = "haze-kit:";

#[derive(Clone, serde::Deserialize)]
pub struct Sample {
    pub id: String,
    pub name: String,
    pub category: String,
    pub path: String,
    #[serde(default)]
    pub original_name: String,
    #[serde(default)]
    pub original_path: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    browse_category: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
}

impl Sample {
    /// Fall back to the stored category for older or unknown catalog metadata.
    pub fn browse_category(&self) -> &str {
        self.browse_category
            .as_deref()
            .filter(|category| BROWSE_CATEGORIES.contains(category))
            .unwrap_or(&self.category)
    }

    /// Show the catalog label, or the original filename for older catalogs.
    pub fn display_filename(&self) -> String {
        self.display_name
            .as_ref()
            .filter(|name| !name.is_empty())
            .cloned()
            .unwrap_or_else(|| {
                Path::new(&self.path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_owned()
            })
    }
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
    search: Vec<String>,
}

fn kit_path(path: &str) -> Option<&Path> {
    let path = Path::new(path);
    let components: Vec<_> = path.components().collect();
    let [Component::Normal(category), Component::Normal(name)] = components.as_slice() else {
        return None;
    };
    (BROWSE_CATEGORIES.iter().any(|c| *category == *c)
        && !path.to_string_lossy().contains(['\\', ':'])
        && name.to_string_lossy().ends_with(".wav"))
    .then_some(path)
}

// Old projects may contain an absolute path to a previous installation.
// Only recognize the exact kit directory structure, then require an indexed path.
fn historical_kit_relative(path: &Path) -> Option<PathBuf> {
    let kit_dir = path.parent()?.parent()?;
    let kits_dir = kit_dir.parent()?;
    if kit_dir.file_name()? != "essentials" || kits_dir.file_name()? != "haze-kits" {
        return None;
    }
    // Manifest paths use forward slashes even when the project was saved on Windows.
    let relative = format!(
        "{}/{}",
        path.parent()?.file_name()?.to_str()?,
        path.file_name()?.to_str()?
    );
    kit_path(&relative).map(Path::to_owned)
}

impl Kit {
    fn read(root: &Path) -> Option<Self> {
        let root = root.canonicalize().ok()?;
        let file = root.join("manifest.json");
        if file.metadata().ok()?.len() > 16 << 20 {
            return None;
        }
        let manifest: Manifest = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        if !matches!(manifest.version, 1 | 2) || manifest.samples.len() > 11_000 {
            return None;
        }
        let (mut ids, mut paths) = (HashMap::new(), HashMap::new());
        for (i, sample) in manifest.samples.iter().enumerate() {
            let path = kit_path(&sample.path)?;
            let category = path.components().next()?;
            let (prefix, number) = sample.id.rsplit_once('-')?;
            if !BROWSE_CATEGORIES.contains(&sample.category.as_str())
                || category.as_os_str() != sample.category.as_str()
                || !CATEGORIES
                    .iter()
                    .any(|c| c.to_ascii_lowercase().replace(' ', "-") == prefix)
                || number.len() != 3
                || !number.bytes().all(|b| b.is_ascii_digit())
                || number == "000"
                || ids.insert(sample.id.clone(), i).is_some()
                || paths.insert(path.to_owned(), i).is_some()
            {
                return None;
            }
        }
        for (i, sample) in manifest.samples.iter().enumerate() {
            for alias in &sample.aliases {
                let path = kit_path(alias)?;
                if paths
                    .insert(path.to_owned(), i)
                    .is_some_and(|previous| previous != i)
                {
                    return None;
                }
            }
        }
        let search = manifest
            .samples
            .iter()
            .map(|s| {
                [
                    &s.id,
                    &s.name,
                    &s.category,
                    &s.path,
                    &s.original_name,
                    &s.original_path,
                    &s.kind,
                ]
                .into_iter()
                .map(String::as_str)
                .chain([
                    s.browse_category(),
                    s.display_name.as_deref().unwrap_or_default(),
                ])
                .chain(s.aliases.iter().map(String::as_str))
                .map(|text| {
                    text.to_lowercase()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>()
                .join("\n")
            })
            .collect();
        Some(Self {
            root,
            samples: manifest.samples,
            ids,
            paths,
            search,
        })
    }

    fn resolve(&self, id: &str) -> Option<PathBuf> {
        let sample = &self.samples[*self.ids.get(id)?];
        let path = self.root.join(&sample.path).canonicalize().ok()?;
        (path.starts_with(&self.root) && path.is_file()).then_some(path)
    }

    fn reference(&self, path: &str) -> Option<String> {
        // Keep native absolute paths intact, including Windows verbatim paths.
        // Normalize foreign Windows paths when opening a project on another OS.
        let native = Path::new(path);
        let normalized =
            (!native.is_absolute() && path.contains('\\')).then(|| path.replace('\\', "/"));
        let path = normalized.as_deref().map_or(native, Path::new);
        let canonical = path.canonicalize().ok();
        let relative = if let Some(path) = canonical.as_ref() {
            path.strip_prefix(&self.root).ok()?.to_owned()
        } else if path.is_absolute() {
            path.strip_prefix(&self.root)
                .ok()
                .filter(|relative| self.paths.contains_key(*relative))
                .map(Path::to_owned)
                .or_else(|| historical_kit_relative(path))?
        } else {
            if self.paths.contains_key(path) {
                path.to_owned()
            } else {
                historical_kit_relative(path)?
            }
        };
        let sample = &self.samples[*self.paths.get(&relative)?];
        Some(format!("{PREFIX}{}", sample.id))
    }

    fn matches(&self, id: &str, query: &str) -> bool {
        let Some(&index) = self.ids.get(id) else {
            return false;
        };
        let query = query
            .to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        !query.is_empty() && self.search[index].contains(&query)
    }
}

fn kit() -> Option<&'static Kit> {
    static KIT: OnceLock<Option<Kit>> = OnceLock::new();
    KIT.get_or_init(|| {
        let installed = paths::bundled_resources().map(|p| p.join("haze-kits/essentials"));
        let development = cfg!(debug_assertions).then(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/haze-kits/essentials")
        });
        installed
            .into_iter()
            .chain(development)
            .find_map(|p| Kit::read(&p))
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
    let kit = kit()?;
    let portable;
    let id = if let Some(id) = reference.strip_prefix(PREFIX) {
        id
    } else {
        portable = kit.reference(reference)?;
        portable.strip_prefix(PREFIX)?
    };
    kit.resolve(id)
}

/// Search the indexed name, provenance, historical paths and sound type.
pub fn matches(id: &str, query: &str) -> bool {
    kit().is_some_and(|kit| kit.matches(id, query))
}

/// Convert a selected kit file to a portable project identity. Other paths remain unchanged.
pub fn reference(path: &str) -> String {
    kit()
        .and_then(|kit| kit.reference(path))
        .unwrap_or_else(|| path.to_owned())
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
        std::fs::write(
            root.join("manifest.json"),
            manifest("Kicks/New kick [001].wav").to_string(),
        )
        .unwrap();
        let kit = Kit::read(&root).unwrap();
        let resolved = kit.resolve("kicks-001").unwrap();
        assert!(resolved.ends_with("Kicks/New kick [001].wav"));
        assert_eq!(
            kit.reference(resolved.to_str().unwrap()).as_deref(),
            Some("haze-kit:kicks-001")
        );
        assert!(kit.resolve("../kicks-001").is_none());
        std::fs::rename(&resolved, root.join("Kicks/Another name [001].wav")).unwrap();
        std::fs::write(
            root.join("manifest.json"),
            manifest("Kicks/Another name [001].wav").to_string(),
        )
        .unwrap();
        assert!(
            Kit::read(&root)
                .unwrap()
                .resolve("kicks-001")
                .unwrap()
                .ends_with("Another name [001].wav")
        );
        std::fs::write(
            root.join("manifest.json"),
            manifest("../outside.wav").to_string(),
        )
        .unwrap();
        assert!(Kit::read(&root).is_none());
        std::fs::write(
            root.join("manifest.json"),
            manifest("Kicks/../outside.wav").to_string(),
        )
        .unwrap();
        assert!(Kit::read(&root).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn migrated_samples_keep_identity_and_searchable_history() {
        let root = std::env::temp_dir().join(format!("haze-kit-alias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("FX")).unwrap();
        std::fs::write(root.join("FX/FX fall bass drop [001].wav"), b"audio").unwrap();
        let manifest = serde_json::json!({"version": 2, "samples": [{
            "id": "bass-008", "name": "FX fall bass drop", "category": "FX",
            "path": "FX/FX fall bass drop [001].wav", "kind": "one-shot",
            "original_name": "BWB FX FALL (7) (BASS DROP).wav",
            "original_path": "BWB/FX/BWB FX FALL (7) (BASS DROP).wav",
            "aliases": ["Bass/Fx fall bass drop [008].wav"]
        }]});
        std::fs::write(root.join("manifest.json"), manifest.to_string()).unwrap();
        let kit = Kit::read(&root).unwrap();
        let old = kit.root.join("Bass/Fx fall bass drop [008].wav");
        assert_eq!(
            kit.reference(old.to_str().unwrap()).as_deref(),
            Some("haze-kit:bass-008")
        );
        assert!(
            kit.resolve("bass-008")
                .unwrap()
                .ends_with("FX fall bass drop [001].wav")
        );
        assert!(kit.matches("bass-008", "FALL (7)"));
        assert!(kit.matches("bass-008", "one-shot"));
        assert!(kit.matches("bass-008", "[008]"));
        assert!(!kit.matches("bass-008", "snare"));
        assert!(!kit.matches("missing", "bass"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn physical_categories_and_old_installation_paths_resolve_to_stable_ids() {
        let root = std::env::temp_dir().join(format!("haze-kit-layout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Vocals")).unwrap();
        std::fs::write(root.join("Vocals/Bounce Chant [001].wav"), b"audio").unwrap();
        let manifest = serde_json::json!({"version": 2, "layout": "category-folders-v1", "samples": [{
            "id": "percussion-001", "name": "Bounce Chant", "category": "Vocals",
            "path": "Vocals/Bounce Chant [001].wav",
            "aliases": ["Percussion/5 bouns chant [001].wav"]
        }]});
        std::fs::write(root.join("manifest.json"), manifest.to_string()).unwrap();
        let kit = Kit::read(&root).unwrap();
        let previous_install =
            root.join("old/share/haze-kits/essentials/Percussion/5 bouns chant [001].wav");
        assert_eq!(
            kit.reference(previous_install.to_str().unwrap()).as_deref(),
            Some("haze-kit:percussion-001")
        );
        assert!(
            kit.resolve("percussion-001")
                .unwrap()
                .ends_with("Vocals/Bounce Chant [001].wav")
        );
        assert_eq!(
            kit.reference(r"C:\Old\share\haze-kits\essentials\Percussion\5 bouns chant [001].wav")
                .as_deref(),
            Some("haze-kit:percussion-001")
        );
        let unrelated = root.join("old/other/essentials/Percussion/5 bouns chant [001].wav");
        assert!(kit.reference(unrelated.to_str().unwrap()).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn browse_metadata_does_not_change_stored_paths_or_legacy_identity() {
        let root = std::env::temp_dir().join(format!("haze-kit-browse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Percussion")).unwrap();
        std::fs::write(root.join("Percussion/5 bouns chant [001].wav"), b"audio").unwrap();
        let manifest = serde_json::json!({"version": 2, "samples": [{
            "id": "percussion-001", "name": "5 bouns chant", "category": "Percussion",
            "path": "Percussion/5 bouns chant [001].wav", "browse_category": "Vocals",
            "display_name": "Bounce Chant 01"
        }, {
            "id": "percussion-002", "name": "Other", "category": "Percussion",
            "path": "Percussion/Other [002].wav", "browse_category": "Unknown"
        }]});
        std::fs::write(root.join("manifest.json"), manifest.to_string()).unwrap();
        let kit = Kit::read(&root).unwrap();
        assert_eq!(kit.samples[0].browse_category(), "Vocals");
        assert_eq!(kit.samples[1].browse_category(), "Percussion");
        assert_eq!(kit.samples[0].display_filename(), "Bounce Chant 01");
        assert!(kit.matches("percussion-001", "vocals"));
        assert!(kit.matches("percussion-001", "bounce"));
        assert!(kit.matches("percussion-001", "bouns"));
        assert!(
            kit.resolve("percussion-001")
                .unwrap()
                .ends_with("Percussion/5 bouns chant [001].wav")
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
