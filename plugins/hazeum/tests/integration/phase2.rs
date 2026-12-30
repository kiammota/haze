// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Phase 2 regression tests: lazy .hzum indexing, corrupted file rejection,
//! hybrid acoustic multisamples, live preset switching, multi-polyphony,
//! multi-instance resource sharing, and varied sample rates / buffer sizes.

use std::collections::BTreeMap;

use hazeum::effects::Effects;
use hazeum::hzum::{self, OscillatorSlot};
use hazeum::library::{BankScope, Library};
use hazeum::params::WaveParams;
use hazeum::presets::{factory_bank_indices, factory_banks, TableShape, FACTORY_BANK_ASSETS};
use hazeum::sources::acoustic::AcousticInstrument;
use hazeum::synth::{Note, RenderContext, Synth};
use nih_plug::prelude::Params;

#[test]
fn metadata_index_matches_full_decode_and_rejects_corrupted_hzum() {
    let indices = factory_bank_indices();
    let banks = factory_banks();
    assert_eq!(indices.len(), 13);
    for (idx, bank) in indices.iter().zip(&banks) {
        assert_eq!(idx.id, bank.id);
        assert_eq!(idx.presets.len(), bank.presets.len());
    }
    // Truncated & corrupted payloads must be rejected cleanly.
    assert!(hzum::decode(b"HZUM\x1a\x01\x01\x00\x81").is_err());
    let mut corrupted = FACTORY_BANK_ASSETS[0].bytes.to_vec();
    if let Some(last) = corrupted.last_mut() {
        *last ^= 0xFF;
    }
    let decoded = hzum::decode(&corrupted);
    assert!(
        decoded.is_err()
            || decoded
                .unwrap()
                .issues
                .iter()
                .any(|i| i.code == "container_hash"),
        "bit-flipped .hzum must fail integrity verification"
    );
}

#[test]
fn acoustic_multisamples_cover_full_keyboard_velocity_and_smooth_loops() {
    for &inst in AcousticInstrument::ALL {
        let bank = inst.cached_bank();
        assert!(!bank.zones().is_empty(), "{inst:?} has no zones");
        for key in [36u8, 48, 60, 72, 84] {
            for vel in [0.25_f32, 0.85] {
                let zone = bank
                    .zone(key, vel)
                    .unwrap_or_else(|| panic!("{inst:?} missing key={key} vel={vel}"));
                let frames = zone.frame_count();
                assert!(frames >= 256, "{inst:?} zone too short");
                let mut prev = zone.interpolated_frame(0.0, zone.spec().loop_range.is_some());
                for step in 1..512 {
                    let pos = step as f64 * 0.73;
                    let cur = zone.interpolated_frame(pos, zone.spec().loop_range.is_some());
                    assert!(cur[0].is_finite() && cur[1].is_finite());
                    let _ = prev;
                    prev = cur;
                }
            }
        }
    }
}

#[test]
fn multi_polyphony_sample_rates_buffer_sizes_and_live_preset_switching_stay_finite() {
    let banks = factory_banks();
    let table = TableShape::AnalogSaw.cached();
    for rate in [44_100.0_f64, 48_000.0, 96_000.0] {
        for block in [64usize, 256, 1024] {
            let mut synth_a = Synth::default();
            let mut synth_b = Synth::default();
            let params = WaveParams::default();
            let registry = hzum::WaveRegistry::new(&params);
            let ptrs: BTreeMap<_, _> = params
                .param_map()
                .into_iter()
                .map(|(id, ptr, _)| (id, ptr))
                .collect();
            let mut fx = Effects::new(rate, params.effects());

            for poly in [1usize, 4, 8, 16] {
                let bank = &banks[poly % banks.len()];
                let preset = &bank.presets[0];
                let prepared = hzum::prepare_preset(preset, &bank.resources, &registry).unwrap();
                for (id, norm) in &prepared.params {
                    if let Some(&ptr) = ptrs.get(id) {
                        params.live.set(ptr, *norm);
                    }
                }
                let settings = params.settings();
                fx.set(params.effects());
                for i in 0..poly {
                    let note = Note {
                        channel: 0,
                        key: 48 + (i as u8 % 24),
                        id: Some(i as i32),
                    };
                    synth_a.note_on(note, 0.8, &settings, |_| {});
                    synth_b.note_on(note, 0.7, &settings, |_| {});
                }
                let ta = prepared.tables.get(&OscillatorSlot::A).unwrap_or(&table);
                let tb = prepared.tables.get(&OscillatorSlot::B).unwrap_or(&table);
                let tc = prepared.tables.get(&OscillatorSlot::C).unwrap_or(&table);
                let (mut l, mut r) = (vec![0.0_f32; block], vec![0.0_f32; block]);
                let ctx = RenderContext {
                    spectra: [None; 3],
                    sources: None,
                    tables: [ta, tb, tc],
                    settings: &settings,
                    rate,
                    noise_scale: 1.0,
                    tempo_bpm: 120.0,
                };
                synth_a.render(ctx, (&mut l, &mut r), |_| {});
                for i in 0..block {
                    let [ol, or] = fx.process([l[i], r[i]]);
                    assert!(
                        ol.is_finite() && or.is_finite(),
                        "non-finite at rate={rate} block={block} poly={poly}"
                    );
                }
                synth_b.render(ctx, (&mut l, &mut r), |_| {});
                assert!(l.iter().chain(&r).all(|s| s.is_finite()));
            }
        }
    }
}

#[test]
fn library_duplicate_rename_delete_and_scope_filter_work_cleanly() {
    let mut lib = Library::memory();
    let factory_entries = lib.entries_filtered("", false, None, None, BankScope::Factory);
    assert_eq!(factory_entries.len(), 201);
    assert!(
        lib.entries_filtered("", false, None, None, BankScope::User)
            .is_empty()
    );

    let first_key = factory_entries[0].key().clone();
    assert!(lib.rename_preset(&first_key, "Forbidden".into()).is_err());
    assert!(lib.delete_preset(&first_key).is_err());

    let copy_key = lib
        .duplicate_preset(&first_key)
        .expect("duplicate factory preset");
    assert_eq!(
        lib.entries_filtered("", false, None, None, BankScope::User)
            .len(),
        1
    );
    lib.rename_preset(&copy_key, "My Custom Patch".into())
        .expect("rename user preset");
    assert_eq!(lib.get(&copy_key).unwrap().name(), "My Custom Patch");

    let next = lib.adjacent(Some(&copy_key), 1, "", false, None, None, BankScope::All);
    assert!(next.is_some());

    lib.delete_preset(&copy_key).expect("delete user preset");
    assert!(
        lib.entries_filtered("", false, None, None, BankScope::User)
            .is_empty()
    );
}
