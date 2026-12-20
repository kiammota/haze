// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::collections::{BTreeMap, HashSet};

use hazeum::params::WaveParams;
use hazeum::presets::{TableShape, FACTORY};
use nih_plug::prelude::Params;

#[test]
fn factory_presets_have_stable_unique_metadata_and_valid_parameter_edits() {
    assert!(FACTORY.len() >= 20, "factory bank should cover multiple sound families");
    let params = WaveParams::default();
    let registry: BTreeMap<_, _> = params.param_map().into_iter().map(|(id, ptr, _)| (id, ptr)).collect();
    let (mut ids, mut names, mut categories) = (HashSet::new(), HashSet::new(), HashSet::new());
    for preset in FACTORY {
        assert!(ids.insert(preset.id), "duplicate ID {}", preset.id);
        assert!(names.insert(preset.name), "duplicate name {}", preset.name);
        assert_eq!(preset.id.len(), 36);
        assert!(!preset.name.trim().is_empty() && !preset.category.trim().is_empty());
        assert!(!preset.tags.is_empty(), "{} has no tags", preset.name);
        categories.insert(preset.category);
        let edits = preset.edits(&params).unwrap_or_else(|err| panic!("{}: {err}", preset.name));
        let mut seen = HashSet::new();
        for (id, value) in edits {
            assert!(seen.insert(id.clone()), "{} has duplicate {id}", preset.name);
            assert!(registry.contains_key(&id), "{} refers to missing {id}", preset.name);
            assert!(value.is_finite() && (0.0..=1.0).contains(&value), "{}: {id} = {value}", preset.name);
        }
        for &(id, plain) in preset.values {
            let ptr = registry.get(id).unwrap_or_else(|| panic!("{}: unknown parameter {id}", preset.name));
            // SAFETY: the parameter registry belongs to the live `params` object.
            let normalized = unsafe { ptr.preview_normalized(plain) };
            // SAFETY: the same pointer remains live.
            let round_trip = unsafe { ptr.preview_plain(normalized) };
            let tolerance = 1e-4_f32.max(plain.abs() * 1e-4);
            assert!((round_trip - plain).abs() <= tolerance, "{}: {id} was clamped", preset.name);
        }
    }
    assert!(categories.len() >= 5);
    assert!(FACTORY.iter().any(|preset| preset.tables.iter().any(|shape| *shape != TableShape::Legacy)));
}

#[cfg(feature = "editor")]
#[test]
fn every_factory_preset_loads_and_renders_audible_unique_audio() {
    use crate::common::{difference, energy, render, RATE};
    use hazeum::oversample::Factor;

    // Each named wavetable is built once and reused across the factory bank.
    let mut tables = BTreeMap::new();
    for preset in FACTORY {
        for shape in preset.tables {
            tables.entry(shape).or_insert_with(|| shape.build());
        }
    }
    let legacy_table = TableShape::Legacy.build();
    let mut previous: Option<(&str, Vec<[f32; 2]>)> = None;
    for preset in FACTORY {
        let params = WaveParams::default();
        let registry: BTreeMap<_, _> = params.param_map().into_iter().map(|(id, ptr, _)| (id, ptr)).collect();
        for (id, normalized) in preset.edits(&params).unwrap() {
            params.live.set(*registry.get(&id).expect("validated parameter ID"), normalized);
        }
        let settings = params.settings();
        let bank = [&legacy_table, &tables[&preset.tables[0]], &tables[&preset.tables[1]], &tables[&preset.tables[2]]];
        assert_eq!([settings.osc_a.table, settings.osc_b.table, settings.osc_c.table], [1, 2, 3], "{}", preset.name);
        let audio = render(
            &settings,
            [bank[settings.osc_a.table], bank[settings.osc_b.table], bank[settings.osc_c.table]],
            RATE,
            Factor::X1,
            8192,
        );
        let mut effects = hazeum::effects::Effects::new(RATE, params.effects());
        let audio: Vec<_> = audio.into_iter().map(|frame| effects.process(frame)).collect();
        assert!(audio.iter().flatten().all(|sample| sample.is_finite()), "{}", preset.name);
        assert!(energy(&audio[1024..]) > 1e-8, "{} rendered silence", preset.name);
        if let Some((name, last)) = &previous {
            assert!(difference(&audio, last) > 1e-8, "{} duplicates {name}", preset.name);
        }
        previous = Some((preset.name, audio));
    }
}
