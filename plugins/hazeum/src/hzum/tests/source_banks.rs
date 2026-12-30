// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::params::WaveParams;
use crate::sources::sample::{SampleBank, SampleZone, SampleZoneSpec};

#[test]
fn sample_banks_round_trip_with_their_oscillator_and_mapping() {
    let params = WaveParams::default();
    let zone = SampleZone::new(
        SampleZoneSpec {
            key_low: 48,
            key_high: 72,
            root_key: 60,
            sample_rate: 48_000.0,
            channels: 2,
            loop_range: Some(1..4),
            ..Default::default()
        },
        vec![0.1, -0.1, 0.2, -0.2, 0.3, -0.3, 0.4, -0.4, 0.5, -0.5],
    )
    .unwrap();
    params
        .sources
        .publish_slot(1, SampleBank::new(vec![zone]).unwrap(), None)
        .unwrap();

    let mut container = Container::new(
        BANK.into(),
        ContainerMeta {
            name: "Bank".into(),
            ..Default::default()
        },
    );
    let preset = capture_preset(
        &params,
        FIRST.into(),
        BANK.into(),
        PresetMeta {
            name: "Sample".into(),
            ..Default::default()
        },
        &mut container.resources,
    )
    .unwrap();
    container.presets.push(preset);
    let decoded = decode(&encode(&container).unwrap()).unwrap();
    let prepared = prepare_preset(
        &decoded.presets[0],
        &decoded.resources,
        &WaveRegistry::new(&params),
    )
    .unwrap();
    assert!(prepared.sources[0].zones().is_empty());
    assert!(prepared.sources[2].zones().is_empty());
    let restored = &prepared.sources[1].zones()[0];
    assert_eq!(restored.spec().key_low, 48);
    assert_eq!(restored.spec().key_high, 72);
    assert_eq!(restored.spec().root_key, 60);
    assert_eq!(restored.spec().loop_range, Some(1..4));
    assert_eq!(restored.frame(2), [0.3, -0.3]);
}

#[test]
fn invalid_sample_resource_cannot_be_applied() {
    let params = WaveParams::default();
    let mut container = fixture();
    let (hash, resource) = Resource::new(ResourceKind::Sample, b"invalid bank".to_vec()).unwrap();
    container.resources.insert(hash.clone(), resource);
    let preset = &mut container.presets[0];
    preset.resources.push(hash.clone());
    preset.sections.insert(
        "sample_banks".into(),
        Value::Map(Map::from([
            ("version".into(), Value::UInt(1)),
            (
                "slots".into(),
                Value::Map(Map::from([("A".into(), Value::String(hash))])),
            ),
        ])),
    );
    let error = prepare_preset(preset, &container.resources, &WaveRegistry::new(&params))
        .err()
        .unwrap();
    assert_eq!(error.code, "sample_bank");
}
