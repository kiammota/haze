// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Deterministic, headless polyphonic rendering benchmark.

use std::hint::black_box;
use std::time::Instant;

use hazeum::{
    filter::Mode,
    params::WaveParams,
    synth::{factory_table, Note, RenderContext, Synth},
};

fn main() {
    let table = factory_table();
    let mut settings = WaveParams::default().settings();
    settings.unison = 2;
    settings.filter.filters[0].mode = Mode::LowPass;
    settings.position = 0.5;
    let start = Instant::now();
    let mut energy = 0.0_f64;
    for _ in 0..3 {
        let mut synth = Synth::default();
        for key in 60..68 {
            synth.note_on(Note { channel: 0, key, id: None }, 0.8, &settings, |_| {});
        }
        let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
        for _ in 0..(48_000 * 5 / 256) {
            left.fill(0.0);
            right.fill(0.0);
            let context = RenderContext {
                spectra: [None; 3],
                sources: None,
                tables: [black_box(&table); 3],
                settings: black_box(&settings),
                rate: 48_000.0,
                noise_scale: 1.0,
                tempo_bpm: 120.0,
            };
            synth.render(context, (&mut left, &mut right), |_| {});
            energy += f64::from(black_box(left[0])).abs();
        }
    }
    println!(
        "rendered_seconds={:.3} elapsed_seconds={:.6} checksum={:.6}",
        3.0 * (48_000 * 5 / 256 * 256) as f64 / 48_000.0,
        start.elapsed().as_secs_f64(),
        black_box(energy)
    );
}
