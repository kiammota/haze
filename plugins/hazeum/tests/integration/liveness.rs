// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::needs_free_lfo_clock;
use crate::matrix::{LfoRate, Polarity, Retrigger, Route, Settings as MatrixSettings, Source, Target};
use crate::oversample::{Factor, Renderer};
use crate::synth::{factory_table, Note, RenderContext, Settings};

#[test]
fn only_an_audible_routed_free_lfo_keeps_the_host_processing() {
    let mut matrix = MatrixSettings::default();
    matrix.lfos[2].retrigger = Retrigger::Free;
    assert!(!needs_free_lfo_clock(&matrix), "unrouted LFO");
    matrix.routes[0] = Route {
        source: Source::Lfo3,
        target: Target::Pan,
        amount: 0.5,
        polarity: Polarity::Native,
    };
    assert!(needs_free_lfo_clock(&matrix));
    matrix.lfos[2].depth = 0.0;
    assert!(!needs_free_lfo_clock(&matrix), "muted LFO");
    matrix.lfos[2].depth = 1.0;
    matrix.routes[0].amount = f32::NAN;
    assert!(!needs_free_lfo_clock(&matrix), "invalid route amount");
    matrix.routes[0].amount = -0.5;
    matrix.routes[0].target = Target::Off;
    assert!(!needs_free_lfo_clock(&matrix), "disabled destination");
    matrix.routes[0].target = Target::Pan;
    matrix.lfos[2].retrigger = Retrigger::Note;
    assert!(!needs_free_lfo_clock(&matrix), "note-retriggered LFO");
    matrix.routes[0].source = Source::Macro1;
    matrix.lfos[2].retrigger = Retrigger::Free;
    assert!(!needs_free_lfo_clock(&matrix), "other source");
}

fn render_note(settings: &Settings, factor: Factor, silence_blocks: usize) -> Vec<[f32; 2]> {
    let table = factory_table();
    let mut renderer = Renderer::new(factor);
    let context = RenderContext {
        spectra: [None; 3],
        sources: None,
        tables: [&table; 3],
        settings,
        rate: 48000.0,
        noise_scale: 1.0,
        tempo_bpm: 120.0,
    };
    let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
    for _ in 0..silence_blocks {
        renderer.render(context, (&mut left, &mut right), |_| {});
    }
    renderer.note_on(
        Note {
            channel: 0,
            key: 69,
            id: Some(1),
        },
        1.0,
        settings,
        |_| {},
    );
    let (mut left, mut right) = (vec![0.0; 4096], vec![0.0; 4096]);
    renderer.render(context, (&mut left, &mut right), |_| {});
    left.into_iter().zip(right).map(|(l, r)| [l, r]).collect()
}

#[test]
fn free_lfo_phase_advances_in_silence_while_note_lfo_retriggers() {
    let mut settings = Settings::default();
    settings.matrix.lfos[0].rate = LfoRate::Hz(2.0);
    settings.matrix.routes[0] = Route {
        source: Source::Lfo1,
        target: Target::Pan,
        amount: 1.0,
        polarity: Polarity::Native,
    };
    for factor in [Factor::X1, Factor::X2, Factor::X4] {
        settings.matrix.lfos[0].retrigger = Retrigger::Free;
        let immediate = render_note(&settings, factor, 0);
        let delayed = render_note(&settings, factor, 24);
        let difference: f64 = immediate[1024..]
            .iter()
            .flatten()
            .zip(delayed[1024..].iter().flatten())
            .map(|(a, b)| f64::from(*a - *b).powi(2))
            .sum();
        assert!(
            difference > 0.01,
            "free LFO did not advance at {factor:?}: {difference}"
        );

        settings.matrix.lfos[0].retrigger = Retrigger::Note;
        let immediate = render_note(&settings, factor, 0);
        let delayed = render_note(&settings, factor, 24);
        assert!(
            immediate
                .iter()
                .flatten()
                .zip(delayed.iter().flatten())
                .all(|(a, b)| (a - b).abs() < 1e-6),
            "note LFO did not retrigger at {factor:?}"
        );
    }
}
