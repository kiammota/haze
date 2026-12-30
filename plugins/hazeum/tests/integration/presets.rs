// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::collections::{BTreeMap, HashSet};

use hazeum::hzum::{self, OscillatorSlot, ParameterRegistry};
use hazeum::params::WaveParams;
use hazeum::presets::{factory_bank_indices, factory_banks, FACTORY_BANK_ASSETS, INIT_PRESET_ID};
use nih_plug::prelude::Params;

#[test]
fn factory_hzum_banks_have_stable_unique_metadata_and_valid_parameter_edits() {
    let indices = factory_bank_indices();
    assert_eq!(
        indices.len(),
        13,
        "expected 13 thematic .hzum factory banks"
    );
    let banks = factory_banks();
    assert_eq!(banks.len(), 13);

    let params = WaveParams::default();
    let registry = hzum::WaveRegistry::new(&params);
    let (mut ids, mut names) = (HashSet::new(), HashSet::new());
    let mut category_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut saw_init = false;

    for (asset, bank) in FACTORY_BANK_ASSETS.iter().zip(&banks) {
        let reencoded = hzum::encode(bank).unwrap_or_else(|e| panic!("{}: {e}", asset.filename));
        assert_eq!(
            reencoded, asset.bytes,
            "{} must remain canonical",
            asset.filename
        );
        for preset in &bank.presets {
            assert!(ids.insert(preset.id.clone()), "duplicate ID {}", preset.id);
            assert!(
                names.insert(preset.meta.name.clone()),
                "duplicate name {}",
                preset.meta.name
            );
            assert_eq!(preset.id.len(), 36);
            assert!(!preset.meta.name.trim().is_empty());
            assert!(
                !preset.meta.tags.is_empty(),
                "{} has no tags",
                preset.meta.name
            );
            if preset.id == INIT_PRESET_ID {
                saw_init = true;
            }
            let cat = preset
                .meta
                .category_path
                .first()
                .cloned()
                .unwrap_or_default();
            *category_counts.entry(cat).or_default() += 1;
            hzum::validate_preset(preset, &bank.resources, &registry)
                .unwrap_or_else(|e| panic!("{}: {e}", preset.meta.name));
            for (id, value) in &preset.params {
                let norm = registry
                    .resolve(id, value)
                    .unwrap_or_else(|e| panic!("{}: {id}: {e}", preset.meta.name));
                assert!(
                    norm.is_finite() && (0.0..=1.0).contains(&norm),
                    "{}: {id} = {norm}",
                    preset.meta.name
                );
            }
        }
    }

    assert!(saw_init, "Init preset must be present in 00_utility.hzum");
    assert_eq!(
        ids.len(),
        201,
        "factory library must contain Init + 200 musical presets"
    );
    let expected = [
        ("Utility", 1),
        ("OG Synths", 40),
        ("Bass & Sub", 20),
        ("Reese Bass", 15),
        ("808 Bass", 15),
        ("Leads", 20),
        ("Pads & Atmospheres", 20),
        ("Piano & Electric Piano", 15),
        ("Accordion & Organ", 10),
        ("Plucks", 15),
        ("Bells & Keys", 15),
        ("Strings", 10),
        ("FX", 5),
    ];
    for (category, count) in expected {
        assert_eq!(
            category_counts.get(category).copied().unwrap_or(0),
            count,
            "unexpected preset count for category {category}"
        );
    }
}

#[cfg(feature = "editor")]
#[test]
fn every_factory_hzum_preset_renders_finite_audible_audio_with_safe_headroom() {
    use crate::common::{difference, energy, render_with_sources, RATE};
    use hazeum::oversample::Factor;
    use hazeum::presets::TableShape;

    let legacy_table = TableShape::Legacy.cached();
    let mut previous: Option<(String, Vec<[f32; 2]>)> = None;

    for bank in factory_banks() {
        for preset in &bank.presets {
            let params = WaveParams::default();
            let registry = hzum::WaveRegistry::new(&params);
            let prepared = hzum::prepare_preset(preset, &bank.resources, &registry)
                .unwrap_or_else(|e| panic!("{}: {e}", preset.meta.name));
            let ptrs: BTreeMap<_, _> = params
                .param_map()
                .into_iter()
                .map(|(id, ptr, _)| (id, ptr))
                .collect();
            for (id, normalized) in &prepared.params {
                if let Some(&ptr) = ptrs.get(id) {
                    params.live.set(ptr, *normalized);
                }
            }
            let settings = params.settings();
            let ta = prepared
                .tables
                .get(&OscillatorSlot::A)
                .unwrap_or(&legacy_table);
            let tb = prepared
                .tables
                .get(&OscillatorSlot::B)
                .unwrap_or(&legacy_table);
            let tc = prepared
                .tables
                .get(&OscillatorSlot::C)
                .unwrap_or(&legacy_table);
            let sources = hazeum::sources::SourceSnapshot {
                banks: prepared.sources.clone(),
                revisions: [1; 3],
                hashes: [0; 3],
            };
            let audio = render_with_sources(
                &settings,
                [ta, tb, tc],
                Some(&sources),
                RATE,
                Factor::X1,
                8192,
            );
            let mut effects = hazeum::effects::Effects::new(RATE, params.effects());
            let audio: Vec<_> = audio
                .into_iter()
                .map(|frame| effects.process(frame))
                .collect();
            assert!(
                audio.iter().flatten().all(|s| s.is_finite()),
                "{}",
                preset.meta.name
            );
            let peak = audio
                .iter()
                .flatten()
                .fold(0.0_f32, |acc, s| acc.max(s.abs()));
            assert!(
                peak < 1.5,
                "{} exceeded nominal headroom (peak = {peak:.3})",
                preset.meta.name
            );
            assert!(
                energy(&audio[1024..]) > 1e-8,
                "{} rendered silence",
                preset.meta.name
            );
            if let Some((name, last)) = &previous {
                assert!(
                    difference(&audio, last) > 1e-8,
                    "{} duplicates {name}",
                    preset.meta.name
                );
            }
            previous = Some((preset.meta.name.clone(), audio));
        }
    }
}
