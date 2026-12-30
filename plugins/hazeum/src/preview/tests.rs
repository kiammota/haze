// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[test]
fn audition_plays_releases_and_preserves_the_host_buffer() {
    let table = crate::synth::factory_table();
    let mut settings = crate::synth::Settings::default();
    settings.matrix.envelopes[0].attack = 0.001;
    settings.matrix.envelopes[0].release = 0.01;
    let context = RenderContext {
        spectra: [None; 3],
        sources: None,
        tables: [&table; 3],
        settings: &settings,
        rate: 48000.0,
        noise_scale: 1.0,
        tempo_bpm: 120.0,
    };
    let key = PreviewKey::default();
    let mut preview = PreviewRenderer::new(Factor::X1);
    let sequence = SequenceSettings::default();
    let (mut left, mut right) = ([0.125; 1024], [0.125; 1024]);
    let (mut direct_left, mut direct_right) = ([0.0; 1024], [0.0; 1024]);
    preview.mix(
        &key,
        Factor::X1,
        context,
        &sequence,
        (&mut left, &mut right),
        (&mut direct_left, &mut direct_right),
    );
    assert!(left.iter().all(|sample| *sample == 0.125));
    key.set(Some(60));
    preview.mix(
        &key,
        Factor::X1,
        context,
        &sequence,
        (&mut left, &mut right),
        (&mut direct_left, &mut direct_right),
    );
    assert!(left.iter().any(|sample| (*sample - 0.125).abs() > 0.01));
    assert!(preview.active());
    key.set(Some(64));
    preview.mix(
        &key,
        Factor::X2,
        context,
        &sequence,
        (&mut left, &mut right),
        (&mut direct_left, &mut direct_right),
    );
    key.set(None);
    for _ in 0..32 {
        left.fill(0.0);
        right.fill(0.0);
        preview.mix(
            &key,
            Factor::X2,
            context,
            &sequence,
            (&mut left, &mut right),
            (&mut direct_left, &mut direct_right),
        );
    }
    assert!(!preview.active());
}
