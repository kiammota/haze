// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[test]
fn damaged_index_rejects_only_its_preset() {
    let bytes = encode(&fixture()).unwrap();
    let mut root = unpack(&bytes);
    let Some(Value::Array(index)) = root.get_mut("index") else {
        panic!()
    };
    let Value::Map(first) = &mut index[0] else {
        panic!()
    };
    first.insert("name".into(), "Changed".into());
    let bad = repack(root, &bytes, true);
    let d = decode(&bad).unwrap();
    assert_eq!(d.presets.len(), 1);
    assert_eq!(d.presets[0].id, SECOND);
    assert!(
        d.issues
            .iter()
            .any(|i| i.severity == Severity::ItemRejected && i.path == "presets[0]")
    );
    assert!(d.into_container().is_err());
}

#[test]
fn invalid_index_does_not_shift_following_blobs() {
    let bytes = encode(&fixture()).unwrap();
    let mut root = unpack(&bytes);
    let Some(Value::Array(index)) = root.get_mut("index") else {
        panic!()
    };
    index[0] = Value::Nil;
    let d = decode(&repack(root, &bytes, true)).unwrap();
    assert_eq!(d.presets.len(), 1);
    assert_eq!(d.presets[0].id, SECOND);
}

#[test]
fn excessive_tags_reject_only_the_affected_item() {
    let bytes = encode(&fixture()).unwrap();
    let mut root = unpack(&bytes);
    let Some(Value::Array(index)) = root.get_mut("index") else {
        panic!()
    };
    let Value::Map(first) = &mut index[0] else {
        panic!()
    };
    first.insert(
        "tags".into(),
        Value::Array(vec![Value::String("tag".into()); MAX_TAGS + 1]),
    );
    let d = decode(&repack(root, &bytes, true)).unwrap();
    assert_eq!(d.presets.len(), 1);
    assert_eq!(d.presets[0].id, SECOND);
}

#[test]
fn damaged_resource_rejects_only_dependent_presets() {
    let mut c = fixture();
    c.presets[1].resources.clear();
    c.presets[1].sections.clear();
    let bytes = encode(&c).unwrap();
    let mut root = unpack(&bytes);
    let Some(Value::Map(resources)) = root.get_mut("resources") else {
        panic!()
    };
    let Value::Map(resource) = resources.values_mut().next().unwrap() else {
        panic!()
    };
    let Some(Value::Bin(data)) = resource.get_mut("data") else {
        panic!()
    };
    data[20] ^= 1;
    let d = decode(&repack(root, &bytes, true)).unwrap();
    assert_eq!(d.presets.len(), 1);
    assert_eq!(d.presets[0].id, SECOND);
    assert!(d.issues.iter().any(|i| i.code == "resource_hash"));
    assert!(d.issues.iter().any(|i| i.code == "missing_resource"));
}

#[test]
fn hash_valid_but_invalid_wavetable_is_rejected() {
    let bytes = encode(&fixture()).unwrap();
    let mut root = unpack(&bytes);
    let mut invalid = wav_bytes(f32::NAN);
    invalid[6..8].copy_from_slice(&1u16.to_le_bytes());
    let hash = digest(&invalid);
    let Some(Value::Map(resources)) = root.get_mut("resources") else {
        panic!()
    };
    resources.insert(
        hash,
        Value::Map(Map::from([
            ("kind".into(), "wavetable".into()),
            ("codec".into(), "raw".into()),
            ("raw_size".into(), Value::UInt(invalid.len() as u64)),
            ("data".into(), Value::Bin(invalid)),
        ])),
    );
    let d = decode(&repack(root, &bytes, true)).unwrap();
    assert_eq!(d.presets.len(), 2);
    assert!(d.issues.iter().any(|i| i.code == "sample"));
    assert!(d.into_container().is_err());
}

#[test]
fn category_cycles_missing_parents_and_duplicate_ids_fail() {
    let mut c = fixture();
    c.categories[0].parent = Some(CATEGORY.into());
    assert_eq!(encode(&c).unwrap_err().code, "category_cycle");
    c.categories[0].parent = Some(BANK.into());
    assert_eq!(encode(&c).unwrap_err().code, "category_parent");
    c.categories[0].parent = None;
    c.categories.push(c.categories[0].clone());
    assert_eq!(encode(&c).unwrap_err().code, "category_id");
}

#[test]
fn duplicate_presets_and_bad_references_fail_writing() {
    let mut c = fixture();
    c.presets[1].id = c.presets[0].id.clone();
    assert_eq!(encode(&c).unwrap_err().code, "duplicate_id");
    let mut c = fixture();
    c.presets[0].resources.push("0".repeat(64));
    assert_eq!(encode(&c).unwrap_err().code, "missing_resource");
}

#[test]
fn container_hash_mismatch_warns_without_hiding_valid_items() {
    let bytes = encode(&fixture()).unwrap();
    let mut root = unpack(&bytes);
    let Some(Value::Map(meta)) = root.get_mut("meta") else {
        panic!()
    };
    meta.insert("name".into(), "Changed".into());
    let changed = repack(root, &bytes, false);
    let d = decode(&changed).unwrap();
    assert_eq!(d.presets.len(), 2);
    assert!(
        d.issues
            .iter()
            .any(|i| i.severity == Severity::Warning && i.code == "container_hash")
    );
    assert_eq!(migrate(&changed).unwrap_err().code, "container_hash");
}

#[test]
fn replacing_a_slot_preserves_opaque_and_shared_resource_references_on_export() {
    let mut bank = fixture();
    let old = bank.presets[0].resources[0].clone();
    // An extension may encode its reference in a form the editor cannot interpret.
    bank.presets[0].extra.insert(
        "opaque_resource".into(),
        Value::Bin(old.as_bytes().to_vec()),
    );
    let table = resource::decode_wavetable(&wav_bytes(0.5)).unwrap();
    bank.presets[0]
        .set_wavetable(OscillatorSlot::A, &table, &mut bank.resources)
        .unwrap();
    assert_eq!(bank.presets[0].resources.len(), 2);
    assert!(bank.presets[0].resources.contains(&old));
    assert_eq!(
        bank.presets[1].resources.as_slice(),
        std::slice::from_ref(&old)
    );
    assert!(bank.resources.contains_key(&old));

    // Exporting only the edited preset must retain the opaque resource too.
    bank.presets.truncate(1);
    bank.resources
        .retain(|hash, _| bank.presets[0].resources.contains(hash));
    let decoded = decode(&encode(&bank).unwrap()).unwrap();
    assert!(decoded.resources.contains_key(&old));
    assert_eq!(
        decoded.presets[0].extra["opaque_resource"],
        Value::Bin(old.as_bytes().to_vec())
    );
    assert!(decoded.presets[0].resources.contains(&old));
}

#[test]
fn conflicting_shared_resources_do_not_partially_change_the_preset() {
    let table = resource::decode_wavetable(&wav_bytes(0.5)).unwrap();
    let (hash, item) = Resource::wavetable(&table).unwrap();
    for (kind, data) in [
        (ResourceKind::Sample, item.data.clone()),
        (ResourceKind::Wavetable, vec![0]),
    ] {
        let mut bank = fixture();
        bank.resources.insert(
            hash.clone(),
            Resource {
                kind,
                data: data.clone(),
                unknown: Map::new(),
            },
        );
        let sections = bank.presets[0].sections.clone();
        let references = bank.presets[0].resources.clone();
        let error = bank.presets[0]
            .set_wavetable(OscillatorSlot::A, &table, &mut bank.resources)
            .unwrap_err();
        assert_eq!(error.code, "resource_conflict");
        assert_eq!(bank.presets[0].sections, sections);
        assert_eq!(bank.presets[0].resources, references);
        assert_eq!(bank.resources[&hash].kind, kind);
        assert_eq!(bank.resources[&hash].data, data);
    }
}

#[test]
fn replacing_an_invalid_slot_does_not_discard_its_contents() {
    let mut bank = fixture();
    let Some(Value::Map(section)) = bank.presets[0].sections.get_mut("wavetables") else {
        panic!()
    };
    let Some(Value::Map(slots)) = section.get_mut("slots") else {
        panic!()
    };
    slots.insert("A".into(), Value::Bool(true));
    let sections = bank.presets[0].sections.clone();
    let references = bank.presets[0].resources.clone();
    let table = resource::decode_wavetable(&wav_bytes(0.5)).unwrap();
    let error = bank.presets[0]
        .set_wavetable(OscillatorSlot::A, &table, &mut bank.resources)
        .unwrap_err();
    assert_eq!(error.code, "resource_reference");
    assert_eq!(bank.presets[0].sections, sections);
    assert_eq!(bank.presets[0].resources, references);
}

#[test]
fn shared_resource_insertion_merges_only_compatible_extensions() {
    let (hash, mut first) = Resource::new(ResourceKind::Sample, vec![1, 2, 3]).unwrap();
    first.unknown.insert("source".into(), "one".into());
    let mut resources = BTreeMap::new();
    Resource::insert_shared(&mut resources, hash.clone(), first.clone()).unwrap();
    let mut second = first.clone();
    second.unknown.insert("license".into(), "example".into());
    Resource::insert_shared(&mut resources, hash.clone(), second.clone()).unwrap();
    assert_eq!(
        resources[&hash].unknown["source"],
        Value::String("one".into())
    );
    assert_eq!(
        resources[&hash].unknown["license"],
        Value::String("example".into())
    );

    second.unknown.insert("source".into(), "two".into());
    second.unknown.insert("new".into(), Value::Bool(true));
    let before = resources[&hash].unknown.clone();
    assert_eq!(
        Resource::insert_shared(&mut resources, hash.clone(), second)
            .unwrap_err()
            .code,
        "resource_conflict"
    );
    assert_eq!(resources[&hash].unknown, before);
    assert_eq!(
        Resource::insert_shared(&mut resources, "0".repeat(64), first)
            .unwrap_err()
            .code,
        "resource_hash"
    );
    assert_eq!(resources.len(), 1);
}
