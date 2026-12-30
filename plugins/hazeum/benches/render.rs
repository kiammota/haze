// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Deterministic, headless polyphonic rendering, 12-FX rack, and live preset
//! switching benchmarks across polyphony levels, sample rates, and buffer sizes.

use std::hint::black_box;
use std::time::Instant;

use hazeum::{
    effects::Effects,
    filter::Mode,
    params::WaveParams,
    presets::{factory_bank_indices, factory_banks, TableShape},
    synth::{Note, RenderContext, Synth},
};

fn bench_polyphony(voices: usize, rate: f64, block: usize, seconds: f64) {
    let table = TableShape::AnalogSaw.cached();
    let mut settings = WaveParams::default().settings();
    settings.unison = 2;
    settings.filter.filters[0].mode = Mode::Ladder;
    settings.position = 0.5;
    let mut effects = Effects::new(rate, WaveParams::default().effects());
    let mut synth = Synth::default();
    for i in 0..voices {
        synth.note_on(
            Note {
                channel: 0,
                key: 48 + (i as u8 % 24),
                id: Some(i as i32),
            },
            0.8,
            &settings,
            |_| {},
        );
    }
    let blocks = ((rate * seconds) as usize) / block;
    let (mut left, mut right) = (vec![0.0_f32; block], vec![0.0_f32; block]);
    let start = Instant::now();
    let mut checksum = 0.0_f64;
    for _ in 0..blocks {
        left.fill(0.0);
        right.fill(0.0);
        let ctx = RenderContext {
            spectra: [None; 3],
            sources: None,
            tables: [black_box(&table); 3],
            settings: black_box(&settings),
            rate,
            noise_scale: 1.0,
            tempo_bpm: 120.0,
        };
        synth.render(ctx, (&mut left, &mut right), |_| {});
        for i in 0..block {
            let [l, r] = effects.process([left[i], right[i]]);
            checksum += f64::from(black_box(l)).abs() + f64::from(black_box(r)).abs();
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let rendered = (blocks * block) as f64 / rate;
    println!(
        "voices={voices:2} rate={rate:7.0} block={block:4} rendered={rendered:.2}s elapsed={elapsed:.4}s realtime_x={:.1}x checksum={checksum:.2}",
        rendered / elapsed.max(1e-9)
    );
}

fn main() {
    let t_idx = Instant::now();
    let indices = factory_bank_indices();
    let idx_ms = t_idx.elapsed().as_secs_f64() * 1000.0;
    let preset_count: usize = indices.iter().map(|b| b.presets.len()).sum();
    println!(
        "hzum_metadata_index banks={} presets={} elapsed_ms={:.3}",
        indices.len(),
        preset_count,
        idx_ms
    );

    let t_dec = Instant::now();
    let banks = factory_banks();
    println!(
        "hzum_full_decode banks={} elapsed_ms={:.3}",
        banks.len(),
        t_dec.elapsed().as_secs_f64() * 1000.0
    );

    for voices in [1, 4, 8, 16] {
        bench_polyphony(voices, 48_000.0, 256, 2.0);
    }
    for (rate, block) in [(44_100.0, 64), (48_000.0, 256), (96_000.0, 1024)] {
        bench_polyphony(8, rate, block, 1.5);
    }
}
