// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! End-to-end checks for the filter, oversampler and effects routing.

use crate::filter::SourceRoute;
use crate::oversample::{Factor, Renderer};
use crate::synth::{factory_table, Note, RenderContext, Settings};

struct Buses {
    main: [Vec<f32>; 2],
    direct: [Vec<f32>; 2],
}

fn render(factor: Factor, route: SourceRoute) -> Buses {
    let table = factory_table();
    let mut settings = Settings::default();
    settings.osc_b.enabled = false;
    settings.osc_c.enabled = false;
    settings.filter.routing.sources[0] = route;
    settings.matrix.envelopes[0].attack = 0.001;
    settings.matrix.envelopes[0].sustain = 1.0;
    let context = RenderContext {
        tables: [&table; 3],
        spectra: [None; 3],
        sources: None,
        settings: &settings,
        rate: 48000.0,
        noise_scale: 1.0,
        tempo_bpm: 120.0,
    };
    let mut renderer = Renderer::new(factor);
    renderer.note_on(
        Note {
            channel: 0,
            key: 69,
            id: None,
        },
        1.0,
        &settings,
        |_| {},
    );
    let mut buses = Buses {
        main: std::array::from_fn(|_| vec![0.0; 2048]),
        direct: std::array::from_fn(|_| vec![0.0; 2048]),
    };
    let [left, right] = &mut buses.main;
    let [direct_left, direct_right] = &mut buses.direct;
    renderer.render_routed(context, (left, right), (direct_left, direct_right), |_| {});
    buses
}

#[test]
fn direct_and_filtered_buses_remain_separate_at_every_oversampling_factor() {
    for factor in [Factor::X1, Factor::X2, Factor::X4] {
        let filtered = render(factor, SourceRoute::Filter1);
        let direct = render(factor, SourceRoute::Direct);
        assert!(filtered.main[0].iter().any(|sample| sample.abs() > 0.01));
        assert!(filtered.direct[0].iter().all(|sample| *sample == 0.0));
        assert!(direct.main[0].iter().all(|sample| *sample == 0.0));
        assert!(direct.direct[0].iter().any(|sample| sample.abs() > 0.01));
        for (a, b) in filtered.main[0].iter().zip(&direct.direct[0]) {
            assert!((a - b).abs() < 1e-6, "{factor:?}: {a} vs {b}");
        }
    }
}

#[test]
fn direct_audio_bypasses_distortion_while_filtered_audio_reaches_it() {
    let mut filtered = render(Factor::X1, SourceRoute::Filter1);
    let mut direct = render(Factor::X1, SourceRoute::Direct);
    let original = direct.direct[0].clone();
    let settings = crate::effects::Settings {
        distortion_mix: 1.0,
        distortion_drive: 8.0,
        ..Default::default()
    };
    let [l, r] = &mut filtered.main;
    let [dl, dr] = &mut filtered.direct;
    crate::process_effect_buses(
        &mut crate::effects::Effects::new(48000.0, settings),
        (l, r),
        (dl, dr),
    );
    let [l, r] = &mut direct.main;
    let [dl, dr] = &mut direct.direct;
    crate::process_effect_buses(
        &mut crate::effects::Effects::new(48000.0, settings),
        (l, r),
        (dl, dr),
    );
    assert_eq!(direct.main[0], original);
    assert!(
        filtered.main[0]
            .iter()
            .zip(original)
            .any(|(a, b)| (a - b).abs() > 0.01)
    );
}
