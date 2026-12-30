// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use hazeum::filter::{FilterSettings, Mode as FilterMode, SourceRoute};
use hazeum::matrix::{OscId, OscParam, Polarity, Route, Source, Target};
use hazeum::oversample::Factor;
use hazeum::synth::{factory_table, Settings};

use crate::common::{difference, energy, magnitude, render, RATE};

#[test]
fn independent_oscillators_have_independent_pitch_and_pan() {
    let table = factory_table();
    let tables = [&table; 3];
    let mut settings = Settings::default();
    settings.matrix.envelopes[0].attack = 0.001;
    settings.matrix.envelopes[0].sustain = 1.0;
    let a = render(&settings, tables, RATE, Factor::X1, 12000);
    settings.osc_a.enabled = false;
    settings.osc_b.enabled = true;
    settings.osc_b.level = 1.0;
    settings.osc_b.octave = 1;
    settings.osc_b.pan = -1.0;
    let b = render(&settings, tables, RATE, Factor::X1, 12000);
    settings.osc_b.enabled = false;
    settings.osc_c.enabled = true;
    settings.osc_c.level = 1.0;
    settings.osc_c.octave = 2;
    settings.osc_c.pan = 1.0;
    let c = render(&settings, tables, RATE, Factor::X1, 12000);

    let (a, b, c) = (&a[7200..], &b[7200..], &c[7200..]);
    assert!(magnitude(a, 0, 440.0, RATE) > 0.02);
    assert!(magnitude(b, 0, 880.0, RATE) > 0.02);
    assert!(magnitude(c, 1, 1760.0, RATE) > 0.02);
    assert!(magnitude(b, 1, 880.0, RATE) < magnitude(b, 0, 880.0, RATE) * 0.02);
    assert!(magnitude(c, 0, 1760.0, RATE) < magnitude(c, 1, 1760.0, RATE) * 0.02);
    assert!(magnitude(b, 0, 440.0, RATE) < magnitude(b, 0, 880.0, RATE) * 0.02);
    assert!(magnitude(c, 1, 880.0, RATE) < magnitude(c, 1, 1760.0, RATE) * 0.02);
}

#[test]
fn unison_detune_blend_and_spread_change_rendered_audio() {
    let table = factory_table();
    let mut settings = Settings::default();
    settings.matrix.envelopes[0].attack = 0.001;
    settings.matrix.envelopes[0].sustain = 1.0;
    settings.unison = 4;
    settings.detune = 25.0;
    settings.spread = 1.0;
    let reference = render(&settings, [&table; 3], RATE, Factor::X1, 12000);
    let mut changes = [settings; 3];
    changes[0].detune = 0.0;
    changes[1].spread = 0.0;
    changes[2].osc_a.blend = 0.0;
    for changed in changes {
        let result = render(&changed, [&table; 3], RATE, Factor::X1, 12000);
        assert!(difference(&reference, &result) > 1e-5);
    }
    assert!(reference.iter().any(|[l, r]| (l - r).abs() > 0.01));
}

#[test]
fn live_matrix_and_filter_controls_reach_the_voice() {
    let table = factory_table();
    let mut settings = Settings::default();
    settings.matrix.envelopes[0].attack = 0.001;
    settings.matrix.envelopes[0].sustain = 1.0;
    settings.position = 0.7;
    let dry = render(&settings, [&table; 3], RATE, Factor::X1, 8192);

    let mut filtered = settings;
    filtered.filter.filters[0] = FilterSettings {
        mode: FilterMode::LowPass,
        cutoff: 100.0,
        resonance: 0.707,
    };
    let filtered = render(&filtered, [&table; 3], RATE, Factor::X1, 8192);
    assert!(energy(&filtered[4096..]) < energy(&dry[4096..]) * 0.12);

    let mut routed = settings;
    routed.matrix.macros[0] = 1.0;
    routed.matrix.routes[15] = Route {
        source: Source::Macro1,
        target: Target::Osc(OscId::A, OscParam::Pan),
        amount: 1.0,
        polarity: Polarity::Native,
    };
    let routed = render(&routed, [&table; 3], RATE, Factor::X1, 8192);
    assert!(difference(&dry, &routed) > 1e-5);
    assert!(
        energy(
            &routed[4096..]
                .iter()
                .map(|[l, _]| [*l, 0.0])
                .collect::<Vec<_>>()
        ) < energy(&routed[4096..]) * 0.02
    );

    // A direct route must bypass an otherwise active filter.
    let mut direct = settings;
    direct.filter.filters[0] = FilterSettings {
        mode: FilterMode::LowPass,
        cutoff: 100.0,
        resonance: 0.707,
    };
    direct.filter.routing.sources[0] = SourceRoute::Direct;
    let direct = render(&direct, [&table; 3], RATE, Factor::X1, 8192);
    assert!(difference(&dry[4096..], &direct[4096..]) < 1e-8);
}

#[test]
fn rates_and_oversampling_produce_finite_audible_audio() {
    let table = factory_table();
    let mut settings = Settings {
        unison: 2,
        detune: 14.0,
        ..Default::default()
    };
    settings.osc_b.enabled = true;
    settings.osc_b.octave = 1;
    settings.osc_c.enabled = true;
    settings.osc_c.octave = -1;
    for rate in [44100.0, 48000.0, 96000.0] {
        for factor in [Factor::X1, Factor::X2, Factor::X4] {
            let audio = render(&settings, [&table; 3], rate, factor, 4096);
            assert!(
                audio.iter().flatten().all(|sample| sample.is_finite()),
                "{rate} {factor:?}"
            );
            assert!(energy(&audio[1024..]) > 1e-6, "{rate} {factor:?}");
        }
    }
}

#[test]
fn independent_tables_and_frame_scanning_change_the_spectrum() {
    use dsp::wavetable::{Wavetable, TABLE_SIZE};

    let table = factory_table();
    let silent = Wavetable::from_frames(&[&[0.0; TABLE_SIZE]]).unwrap();
    let mut settings = Settings::default();
    settings.matrix.envelopes[0].attack = 0.001;
    settings.matrix.envelopes[0].sustain = 1.0;
    let sine = render(
        &settings,
        [&table, &silent, &silent],
        RATE,
        Factor::X1,
        12000,
    );
    settings.position = 1.0;
    let square = render(
        &settings,
        [&table, &silent, &silent],
        RATE,
        Factor::X1,
        12000,
    );
    let (sine, square) = (&sine[7200..], &square[7200..]);
    assert!(magnitude(square, 0, 1320.0, RATE) > magnitude(sine, 0, 1320.0, RATE) * 20.0 + 0.01);

    settings.osc_a.enabled = false;
    settings.osc_b.enabled = true;
    settings.osc_b.level = 1.0;
    settings.osc_b.follow_position = false;
    settings.osc_b.position = 0.0;
    let muted = render(&settings, [&table, &silent, &table], RATE, Factor::X1, 8192);
    let audible = render(
        &settings,
        [&silent, &table, &silent],
        RATE,
        Factor::X1,
        8192,
    );
    assert!(energy(&muted[2048..]) < 1e-12);
    assert!(energy(&audible[2048..]) > 1e-5);

    settings.osc_b.enabled = false;
    settings.osc_c.enabled = true;
    settings.osc_c.level = 1.0;
    let muted = render(&settings, [&table, &table, &silent], RATE, Factor::X1, 8192);
    let audible = render(
        &settings,
        [&silent, &silent, &table],
        RATE,
        Factor::X1,
        8192,
    );
    assert!(energy(&muted[2048..]) < 1e-12);
    assert!(energy(&audible[2048..]) > 1e-5);
}
