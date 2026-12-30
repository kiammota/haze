// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

const BANK: &str = "a9c78d3b-7055-44b5-8728-e9d1e9bf1ec0";
const CATEGORY: &str = "2a218ed9-b468-4e55-87ce-a3b47b45707d";
const FIRST: &str = "709ec08d-7377-4ee0-a8c2-c495adbd19d7";
const SECOND: &str = "26570db4-c595-4bc6-8a37-38b768f253da";

fn wav_bytes(sample: f32) -> Vec<u8> {
    let mut b = b"HZWT".to_vec();
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1024u32.to_le_bytes());
    for _ in 0..1024 {
        b.extend_from_slice(&sample.to_le_bytes());
    }
    b
}
fn fixture() -> Container {
    let mut c = Container::new(
        BANK.into(),
        ContainerMeta {
            name: "Test bank".into(),
            ..Default::default()
        },
    );
    c.categories.push(Category {
        id: CATEGORY.into(),
        name: "Bass".into(),
        ..Default::default()
    });
    let (hash, item) = Resource::new(ResourceKind::Wavetable, wav_bytes(0.25)).unwrap();
    c.resources.insert(hash.clone(), item);
    for (id, name) in [(FIRST, "One"), (SECOND, "Two")] {
        let mut p = Preset::new(
            id.into(),
            BANK.into(),
            PresetMeta {
                name: name.into(),
                category_path: vec!["Bass".into()],
                tags: vec!["warm".into()],
                ..Default::default()
            },
        );
        p.category_id = Some(CATEGORY.into());
        p.params.insert("level".into(), ParamValue::Normalized(0.5));
        p.resources.push(hash.clone());
        p.sections.insert(
            "wavetables".into(),
            Value::Map(Map::from([
                ("version".into(), Value::UInt(1)),
                (
                    "slots".into(),
                    Value::Map(Map::from([("A".into(), Value::String(hash.clone()))])),
                ),
            ])),
        );
        c.presets.push(p);
    }
    c
}
fn unpack(bytes: &[u8]) -> Map {
    let Value::Map(m) = value::decode(&bytes[HEADER_BYTES..], true).unwrap() else {
        panic!("map")
    };
    m
}
fn repack(mut m: Map, header: &[u8], fix_hash: bool) -> Vec<u8> {
    if fix_hash {
        let Some(Value::Map(integrity)) = m.get_mut("integrity") else {
            panic!("integrity")
        };
        integrity.insert("container_hash".into(), Value::String(ZERO_HASH.into()));
        let hash = digest(&value::encode(&Value::Map(m.clone())).unwrap());
        let Some(Value::Map(integrity)) = m.get_mut("integrity") else {
            panic!("integrity")
        };
        integrity.insert("container_hash".into(), Value::String(hash));
    }
    let mut out = header[..HEADER_BYTES].to_vec();
    out.extend(value::encode(&Value::Map(m)).unwrap());
    out
}

mod codec;
mod validation;
mod migration;
mod synth;
mod files;
mod source_banks;
