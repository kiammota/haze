// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::path::PathBuf;

use hazeum::hzum::{self, Container, ContainerMeta};
use hazeum::library::{ConflictPolicy, ImportPreview, Library};

struct Temporary(PathBuf);

impl Temporary {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("hazeum-library-{}", hzum::new_id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn bank() -> Container {
    let mut bank = hazeum::presets::factory_bank();
    bank.id = hzum::new_id();
    bank.meta = ContainerMeta {
        name: "Test bank".into(),
        ..Default::default()
    };
    bank.presets.truncate(3);
    for preset in &mut bank.presets {
        preset.id = hzum::new_id();
        preset.origin.container_id = bank.id.clone();
        preset.origin.preset_id = preset.id.clone();
    }
    bank
}

#[test]
fn search_favorites_and_selection_survive_reopening() {
    let temp = Temporary::new();
    let path = temp.0.join("library.hzlib");
    let source = bank();
    let preview = ImportPreview::from_container(source).unwrap();
    let keys: Vec<_> = preview.entries().iter().map(|e| e.key().clone()).collect();
    let name = preview.entries()[1].name().to_owned();
    let mut library = Library::at(path.clone()).unwrap();
    let result = library
        .install(preview, &keys[1..2], ConflictPolicy::Reject)
        .unwrap();
    assert_eq!(result.installed, 1);
    assert!(library.get(&keys[0]).is_none());
    assert!(library.get(&keys[2]).is_none());
    assert_eq!(
        library
            .entries(&name.to_uppercase(), false)
            .iter()
            .filter(|e| e.key() == &keys[1])
            .count(),
        1
    );
    library.toggle_favorite(&keys[1]).unwrap();
    let reopened = Library::at(path).unwrap();
    assert!(reopened.is_favorite(&keys[1]));
    assert_eq!(reopened.entries("", true).len(), 1);
}

#[test]
fn conflict_rejection_is_atomic_and_replace_preserves_favorite() {
    let temp = Temporary::new();
    let path = temp.0.join("library.hzlib");
    let source = bank();
    let preview = ImportPreview::from_container(source.clone()).unwrap();
    let keys: Vec<_> = preview.entries().iter().map(|e| e.key().clone()).collect();
    let mut library = Library::at(path.clone()).unwrap();
    library
        .install(preview, &keys[..1], ConflictPolicy::Reject)
        .unwrap();
    library.toggle_favorite(&keys[0]).unwrap();
    let mut changed = source.clone();
    changed
        .presets
        .iter_mut()
        .find(|p| p.id == keys[0].preset_id)
        .unwrap()
        .meta
        .description
        .push_str(" changed");
    let preview = ImportPreview::from_container(changed.clone()).unwrap();
    assert!(
        library
            .install(preview, &keys[..2], ConflictPolicy::Reject)
            .is_err()
    );
    assert!(library.get(&keys[1]).is_none());
    let preview = ImportPreview::from_container(changed).unwrap();
    let result = library
        .install(preview, &keys[..2], ConflictPolicy::Replace)
        .unwrap();
    assert_eq!(result.replaced, 1);
    assert_eq!(result.installed, 1);
    assert!(library.is_favorite(&keys[0]));
    assert!(Library::at(path).unwrap().is_favorite(&keys[0]));
}

#[test]
fn replacing_across_banks_moves_favorites_and_removes_the_old_row() {
    let source = bank();
    let preview = ImportPreview::from_container(source.clone()).unwrap();
    let key = preview.entries()[0].key().clone();
    let mut library = Library::memory();
    library
        .install(preview, std::slice::from_ref(&key), ConflictPolicy::Reject)
        .unwrap();
    library.toggle_favorite(&key).unwrap();
    let mut changed = source;
    changed.id = hzum::new_id();
    changed
        .presets
        .iter_mut()
        .find(|p| p.id == key.preset_id)
        .unwrap()
        .meta
        .description
        .push_str(" updated");
    let preview = ImportPreview::from_container(changed).unwrap();
    let new_key = preview.entries()[0].key().clone();
    let result = library
        .install(
            preview,
            std::slice::from_ref(&new_key),
            ConflictPolicy::Replace,
        )
        .unwrap();
    assert_eq!(result.replaced, 1);
    assert!(library.get(&key).is_none());
    assert!(library.is_favorite(&new_key));
}

#[test]
fn export_contains_only_selected_presets_and_referenced_resources() {
    let temp = Temporary::new();
    let preview = ImportPreview::from_container(bank()).unwrap();
    let keys: Vec<_> = preview.entries().iter().map(|e| e.key().clone()).collect();
    let mut library = Library::memory();
    library
        .install(preview, &keys, ConflictPolicy::Reject)
        .unwrap();
    let export = temp.0.join("selected [001].hzum");
    library.export(&export, &keys[1..2]).unwrap();
    let decoded = hzum::read(&export).unwrap().into_container().unwrap();
    assert_eq!(decoded.presets.len(), 1);
    assert_eq!(decoded.presets[0].id, keys[1].preset_id);
    assert!(
        decoded
            .resources
            .keys()
            .all(|hash| decoded.presets[0].resources.contains(hash))
    );
}

#[test]
fn corrupt_library_is_preserved_and_stale_instances_merge_favorites() {
    let temp = Temporary::new();
    let path = temp.0.join("library.hzlib");
    let mut first = Library::at(path.clone()).unwrap();
    let mut second = Library::at(path.clone()).unwrap();
    let keys: Vec<_> = first
        .entries("", false)
        .iter()
        .take(2)
        .map(|e| e.key().clone())
        .collect();
    first.toggle_favorite(&keys[0]).unwrap();
    second.toggle_favorite(&keys[1]).unwrap();
    let reopened = Library::at(path.clone()).unwrap();
    assert!(reopened.is_favorite(&keys[0]) && reopened.is_favorite(&keys[1]));
    std::fs::write(&path, b"broken").unwrap();
    assert!(first.toggle_favorite(&keys[0]).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"broken");
}

#[test]
fn a_container_with_a_bad_integrity_hash_is_never_offered_for_import() {
    let temp = Temporary::new();
    let path = temp.0.join("damaged.hzum");
    let mut bytes = hzum::encode(&bank()).unwrap();
    let index = bytes
        .windows(b"Test bank".len())
        .position(|w| w == b"Test bank")
        .unwrap();
    bytes[index + 5] = b'B';
    std::fs::write(&path, bytes).unwrap();
    assert!(
        ImportPreview::read(&path)
            .unwrap_err()
            .contains("integrity")
    );
}

#[test]
fn legacy_banks_are_migrated_before_install_without_changing_the_source() {
    use hazeum::hzum::{Map, Value};
    let mut source = bank();
    source.version.minor = 0;
    let (hash, res) =
        hzum::Resource::wavetable(&hazeum::presets::TableShape::AnalogSaw.cached()).unwrap();
    source.resources.insert(hash.clone(), res);
    let preset = &mut source.presets[0];
    let legacy_id = preset.id.clone();
    preset.sections.remove("factory_tables");
    preset.sections.remove("wavetables");
    if !preset.resources.contains(&hash) {
        preset.resources.push(hash.clone());
    }
    let resource = Value::String(hash);
    preset.sections.insert(
        "wavetable".into(),
        Value::Map(Map::from([
            ("version".into(), Value::UInt(1)),
            ("resource".into(), resource.clone()),
        ])),
    );
    let temp = Temporary::new();
    let path = temp.0.join("legacy.hzum");
    hzum::write_atomic(&path, &source).unwrap();
    let preview = ImportPreview::read(&path).unwrap();
    let entry = preview
        .entries()
        .iter()
        .find(|e| e.key().preset_id == legacy_id)
        .unwrap();
    let migrated = entry.preset();
    assert!(!migrated.sections.contains_key("wavetable"));
    let Value::Map(section) = &migrated.sections["wavetables"] else {
        panic!("invalid migration")
    };
    let Value::Map(slots) = &section["slots"] else {
        panic!("invalid migration")
    };
    assert_eq!(slots["Legacy"], resource);
    assert_eq!(hzum::read(&path).unwrap().version.minor, 0);
    let key = entry.key().clone();
    Library::memory()
        .install(preview, &[key], ConflictPolicy::Reject)
        .unwrap();
}

#[test]
fn invalid_synth_state_is_rejected_only_when_selected() {
    let mut source = bank();
    let invalid = source.presets[0].id.clone();
    source.presets[0].params.insert(
        "unknown-parameter".into(),
        hzum::ParamValue::Normalized(0.5),
    );
    let preview = ImportPreview::from_container(source.clone()).unwrap();
    let bad = preview
        .entries()
        .iter()
        .find(|e| e.key().preset_id == invalid)
        .unwrap()
        .key()
        .clone();
    let good = preview
        .entries()
        .iter()
        .find(|e| e.key().preset_id != invalid)
        .unwrap()
        .key()
        .clone();
    let mut library = Library::memory();
    assert!(
        library
            .install(
                preview.clone(),
                &[good.clone(), bad],
                ConflictPolicy::Reject
            )
            .is_err()
    );
    assert!(library.get(&good).is_none());
    assert_eq!(
        library
            .install(preview, std::slice::from_ref(&good), ConflictPolicy::Reject)
            .unwrap()
            .installed,
        1
    );
}
