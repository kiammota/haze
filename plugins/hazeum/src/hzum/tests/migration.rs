// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn legacy() -> Container {
    let mut c = fixture();
    c.version.minor = 0;
    let hash = c.resources.keys().next().unwrap().clone();
    c.presets[0].sections.remove("wavetables");
    c.presets[0].sections.insert(
        "wavetable".into(),
        Value::Map(Map::from([
            ("version".into(), Value::UInt(1)),
            ("resource".into(), Value::String(hash)),
            ("future".into(), Value::Bool(true)),
        ])),
    );
    c
}

#[test]
fn migrates_legacy_table_without_losing_extensions_or_identity() {
    let old = legacy();
    let bytes = encode(&old).unwrap();
    let migrated = migrate(&bytes).unwrap();
    assert_eq!(migrated.version, SchemaVersion { major: 1, minor: 1 });
    assert_eq!(migrated.presets[0].id, FIRST);
    assert_eq!(migrated.presets[0].revision, old.presets[0].revision);
    assert_eq!(migrated.presets[0].origin.container_id, BANK);
    assert!(!migrated.presets[0].sections.contains_key("wavetable"));
    assert!(migrated.presets[0].sections.contains_key("lfo_shapes"));
    let Value::Map(section) = &migrated.presets[0].sections["wavetables"] else {
        panic!()
    };
    assert_eq!(section.get("future"), Some(&Value::Bool(true)));
    let Some(Value::Map(slots)) = section.get("slots") else {
        panic!()
    };
    assert!(matches!(slots.get("Legacy"), Some(Value::String(_))));
    let bytes = encode(&migrated).unwrap();
    assert_eq!(encode(&migrate(&bytes).unwrap()).unwrap(), bytes);
}

#[test]
fn rejects_conflicting_legacy_sections() {
    let mut old = legacy();
    old.presets[0]
        .sections
        .insert("wavetables".into(), Value::Map(Map::new()));
    assert_eq!(
        migrate(&encode(&old).unwrap()).unwrap_err().code,
        "migration_conflict"
    );
}

#[test]
fn future_minor_is_not_downgraded() {
    let mut c = fixture();
    c.version.minor = 9;
    let bytes = encode(&c).unwrap();
    assert_eq!(encode(&migrate(&bytes).unwrap()).unwrap(), bytes);
}
