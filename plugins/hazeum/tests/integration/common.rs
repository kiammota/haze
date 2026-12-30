// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use dsp::wavetable::Wavetable;
use hazeum::oversample::{Factor, Renderer};
use hazeum::synth::{Note, RenderContext, Settings};

pub const RATE: f64 = 48000.0;
pub const NOTE: Note = Note {
    channel: 0,
    key: 69,
    id: Some(1),
};

pub fn context<'a>(
    settings: &'a Settings,
    tables: [&'a Wavetable; 3],
    rate: f64,
) -> RenderContext<'a> {
    RenderContext {
        tables,
        spectra: [None; 3],
        sources: None,
        settings,
        rate,
        noise_scale: 1.0,
        tempo_bpm: 120.0,
    }
}

/// Render a fresh instance so that differences cannot be caused by voice history.
pub fn render(
    settings: &Settings,
    tables: [&Wavetable; 3],
    rate: f64,
    factor: Factor,
    frames: usize,
) -> Vec<[f32; 2]> {
    render_with_sources(settings, tables, None, rate, factor, frames)
}

/// Render a fresh instance with an optional sample bank snapshot for acoustic/multisample presets.
pub fn render_with_sources(
    settings: &Settings,
    tables: [&Wavetable; 3],
    sources: Option<&hazeum::sources::SourceSnapshot>,
    rate: f64,
    factor: Factor,
    frames: usize,
) -> Vec<[f32; 2]> {
    let mut renderer = Renderer::new(factor);
    renderer.set_mode(settings.voice_mode, |_| {});
    renderer.note_on(NOTE, 1.0, settings, |_| {});
    let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
    renderer.render(
        RenderContext {
            sources,
            ..context(settings, tables, rate)
        },
        (&mut left, &mut right),
        |_| {},
    );
    left.into_iter().zip(right).map(|(l, r)| [l, r]).collect()
}

pub fn energy(samples: &[[f32; 2]]) -> f64 {
    samples
        .iter()
        .flatten()
        .map(|x| f64::from(*x).powi(2))
        .sum::<f64>()
        / (samples.len() * 2) as f64
}

pub fn difference(a: &[[f32; 2]], b: &[[f32; 2]]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(a, b)| f64::from(*a - *b).powi(2))
        .sum::<f64>()
        / (a.len() * 2) as f64
}

/// Single-frequency projection, normalized by the window length.
pub fn magnitude(samples: &[[f32; 2]], channel: usize, frequency: f64, rate: f64) -> f64 {
    let (real, imaginary) =
        samples
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(real, imaginary), (i, frame)| {
                let phase = std::f64::consts::TAU * frequency * i as f64 / rate;
                (
                    real + f64::from(frame[channel]) * phase.cos(),
                    imaginary + f64::from(frame[channel]) * phase.sin(),
                )
            });
    real.hypot(imaginary) / samples.len() as f64
}
