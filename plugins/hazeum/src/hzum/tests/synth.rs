// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::params::WaveParams;

#[test]
fn all_host_parameters_round_trip_through_stable_names() {
    let p = WaveParams::default();
    let registry = WaveRegistry::new(&p);
    let captured = capture(&p).unwrap();
    for (id, value) in &captured {
        let actual = registry
            .resolve(id, value)
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        let expected = registry.from_normalized(id, actual).unwrap();
        assert_eq!(&expected, value, "{id}");
    }
    assert!(matches!(captured["filter-mode"], ParamValue::Enum(_)));
    assert!(matches!(captured["cutoff"], ParamValue::Normalized(_)));
    assert!(
        registry
            .resolve("filter-mode", &ParamValue::Normalized(0.5))
            .is_err()
    );
    assert!(
        registry
            .resolve("unknown", &ParamValue::Normalized(0.5))
            .is_err()
    );
    assert!(
        registry
            .resolve("filter-mode", &ParamValue::Enum("unknown".into()))
            .is_err()
    );
}

#[test]
fn snapshots_tables_and_shapes_and_prepares_them_before_apply() {
    let p = WaveParams::default();
    let mut shape = p.shapes.snapshot();
    shape.lfos[0].points[1].y = 0.25;
    p.shapes.publish(shape).unwrap();
    let mut resources = BTreeMap::new();
    let preset = capture_preset_with(
        &p,
        FIRST.into(),
        BANK.into(),
        PresetMeta {
            name: "Shape".into(),
            ..Default::default()
        },
        &mut resources,
        |id, value| if id == "level" { 0.75 } else { value },
    )
    .unwrap();
    let mut container = Container::new(
        BANK.into(),
        ContainerMeta {
            name: "Bank".into(),
            ..Default::default()
        },
    );
    container.presets.push(preset);
    container.resources = resources;
    let decoded = decode(&encode(&container).unwrap()).unwrap();
    let registry = WaveRegistry::new(&p);
    validate_preset(&decoded.presets[0], &decoded.resources, &registry).unwrap();
    let prepared = prepare_preset(&decoded.presets[0], &decoded.resources, &registry).unwrap();
    assert_eq!(prepared.tables.len(), 4);
    assert_eq!(prepared.params["level"], 0.75);
    assert_eq!(prepared.shapes, Some(shape));
    assert_eq!(
        prepared.tables[&OscillatorSlot::Legacy].frame(0),
        p.table.snapshot().frame(0)
    );
}

#[test]
fn capturing_into_a_shared_bank_preserves_extensions_and_rejects_conflicts() {
    let params = WaveParams::default();
    let meta = || PresetMeta {
        name: "Captured".into(),
        ..Default::default()
    };
    let mut resources = BTreeMap::new();
    capture_preset(&params, FIRST.into(), BANK.into(), meta(), &mut resources).unwrap();
    let hash = resources.keys().next().unwrap().clone();
    resources
        .get_mut(&hash)
        .unwrap()
        .unknown
        .insert("source".into(), "original".into());

    capture_preset(&params, SECOND.into(), BANK.into(), meta(), &mut resources).unwrap();
    assert_eq!(
        resources[&hash].unknown["source"],
        Value::String("original".into())
    );

    resources.get_mut(&hash).unwrap().kind = ResourceKind::Sample;
    let count = resources.len();
    let error =
        capture_preset(&params, SECOND.into(), BANK.into(), meta(), &mut resources).unwrap_err();
    assert_eq!(error.code, "resource_conflict");
    assert_eq!(resources.len(), count);
    assert_eq!(resources[&hash].kind, ResourceKind::Sample);
    assert_eq!(
        resources[&hash].unknown["source"],
        Value::String("original".into())
    );
}

#[test]
fn missing_shapes_are_explicit_and_bad_shapes_rejected() {
    let p = WaveParams::default();
    let registry = WaveRegistry::new(&p);
    let mut preset = fixture().presets.remove(0);
    preset
        .params
        .insert("unknown-parameter".into(), ParamValue::Normalized(0.5));
    let resources = fixture().resources;
    assert!(
        matches!(prepare_preset(&preset, &resources, &registry), Err(e) if e.code == "parameter")
    );
    preset.params.clear();
    assert!(
        prepare_preset(&preset, &resources, &registry)
            .unwrap()
            .shapes
            .is_none()
    );
    preset.sections.insert("lfo_shapes".into(), Value::Nil);
    assert_eq!(
        validate_preset(&preset, &resources, &registry)
            .unwrap_err()
            .code,
        "lfo_shapes"
    );
}

#[test]
fn selected_resource_validation_cannot_be_bypassed() {
    let p = WaveParams::default();
    let registry = WaveRegistry::new(&p);
    let mut c = fixture();
    c.presets[0].params.clear();
    let selected = BTreeSet::new();
    let validated = validate_selected_resources(&c.resources, &selected).unwrap();
    assert_eq!(
        validate_preset_with_resources(&c.presets[0], &validated, &registry)
            .unwrap_err()
            .code,
        "unvalidated_resource"
    );
    let selected = c.resources.keys().cloned().collect();
    let validated = validate_selected_resources(&c.resources, &selected).unwrap();
    validate_preset_with_resources(&c.presets[0], &validated, &registry).unwrap();
}

#[test]
fn wavetable_limits_are_checked_before_fft() {
    use dsp::wavetable::MAX_SOURCE_AMPLITUDE;
    assert!(resource::validate_wavetable(&wav_bytes(MAX_SOURCE_AMPLITUDE)).is_ok());
    assert!(resource::validate_wavetable(&wav_bytes(MAX_SOURCE_AMPLITUDE * 2.0)).is_err());
    assert!(resource::validate_wavetable(&wav_bytes(f32::INFINITY)).is_err());
    let mut invalid = wav_bytes(0.0);
    invalid[6..8].copy_from_slice(&257u16.to_le_bytes());
    assert!(resource::decode_wavetable(&invalid).is_err());
    let mut truncated = wav_bytes(0.0);
    truncated.pop();
    assert!(resource::decode_wavetable(&truncated).is_err());
}
