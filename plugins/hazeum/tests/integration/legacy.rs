// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use hazeum::params::WaveParams;
use nih_plug::prelude::Params;

// The host sees these IDs, order, default values and current plain range endpoints.
// Keep the original prefix stable when adding new parameters. Unison and filter
// modes were expanded, which changes normalized automation from older versions.
const LEGACY: &[(&str, f32, f32, f32)] = &[
    ("oversampling", 0.0, 0.0, 2.0),
    ("frame-size", 3.0, 0.0, 4.0),
    ("position", 0.0, 0.0, 1.0),
    ("voices", 1.0, 1.0, 16.0),
    ("detune", 12.0, 0.0, 100.0),
    ("spread", 0.5, 0.0, 1.0),
    ("phase", 0.0, 0.0, 1.0),
    ("sub", 0.0, 0.0, 1.0),
    ("noise", 0.0, 0.0, 1.0),
    ("attack", 0.008, 0.001, 5.0),
    ("decay", 0.18, 0.001, 5.0),
    ("sustain", 0.75, 0.0, 1.0),
    ("release", 0.22, 0.001, 5.0),
    ("level", 0.2, 0.0, 1.0),
    ("filter-mode", 0.0, 0.0, 12.0),
    ("cutoff", 12000.0, 20.0, 20000.0),
    ("resonance", 0.707, 0.5, 20.0),
    ("mod-mode", 0.0, 0.0, 3.0),
    ("mod-ratio", 1.0, 0.125, 8.0),
    ("mod-depth", 0.0, 0.0, 1.0),
    ("warp-mode", 0.0, 0.0, 5.0),
    ("warp-amount", 0.0, 0.0, 1.0),
    ("voice-mode", 0.0, 0.0, 2.0),
    ("glide", 0.0, 0.0, 2.0),
    ("fx_chorus-mix", 0.0, 0.0, 1.0),
    ("fx_chorus-rate", 0.8, 0.1, 5.0),
    ("fx_chorus-depth", 0.5, 0.0, 1.0),
    ("fx_delay-mix", 0.0, 0.0, 1.0),
    ("fx_delay-time", 0.25, 0.01, 1.5),
    ("fx_delay-feedback", 0.35, 0.0, 0.9),
    ("fx_delay-mode", 0.0, 0.0, 1.0),
    ("lfo1_wave", 0.0, 0.0, 3.0),
    ("lfo1_rate", 1.0, 0.02, 40.0),
    ("lfo2_wave", 0.0, 0.0, 3.0),
    ("lfo2_rate", 1.0, 0.02, 40.0),
    ("route1_source", 0.0, 0.0, 4.0),
    ("route1_target", 0.0, 0.0, 7.0),
    ("route1_amount", 0.0, -1.0, 1.0),
    ("route2_source", 0.0, 0.0, 4.0),
    ("route2_target", 0.0, 0.0, 7.0),
    ("route2_amount", 0.0, -1.0, 1.0),
    ("route3_source", 0.0, 0.0, 4.0),
    ("route3_target", 0.0, 0.0, 7.0),
    ("route3_amount", 0.0, -1.0, 1.0),
    ("route4_source", 0.0, 0.0, 4.0),
    ("route4_target", 0.0, 0.0, 7.0),
    ("route4_amount", 0.0, -1.0, 1.0),
];

#[test]
fn legacy_automation_ids_defaults_and_current_ranges_are_stable() {
    let params = WaveParams::default();
    let map = params.param_map();
    assert!(map.len() >= LEGACY.len());
    for ((id, ptr, _), &(expected, default, low, high)) in map.iter().zip(LEGACY) {
        assert_eq!(id, expected, "legacy parameter order changed");
        // SAFETY: the parameter pointers belong to `params`, which remains alive throughout.
        let actual = unsafe {
            [
                ptr.default_plain_value(),
                ptr.preview_plain(0.0),
                ptr.preview_plain(1.0),
            ]
        };
        for (value, expected_value) in actual.into_iter().zip([default, low, high]) {
            let tolerance = 1e-5_f32.max(expected_value.abs() * 1e-5);
            assert!(
                (value - expected_value).abs() <= tolerance,
                "{id}: {value} != {expected_value}"
            );
        }
    }
}

#[test]
fn all_parameters_have_unique_ids_and_finite_normalized_mappings() {
    let params = WaveParams::default();
    let mut ids = std::collections::HashSet::new();
    for (id, ptr, _) in params.param_map() {
        assert!(ids.insert(id.clone()), "duplicate parameter {id}");
        // SAFETY: `params` owns this pointer until the end of the test.
        for normalized in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let plain = unsafe { ptr.preview_plain(normalized) };
            let round_trip = unsafe { ptr.preview_normalized(plain) };
            assert!(
                plain.is_finite() && round_trip.is_finite(),
                "{id} has a non-finite mapping"
            );
            assert!(
                (0.0..=1.0).contains(&round_trip),
                "{id} maps outside its normalized range"
            );
        }
    }
}
