// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! End-to-end checks for alternate oscillator sources in the actual voice renderer.

use super::*;
use crate::sources::sample::{SampleBank, SampleZone, SampleZoneSpec};
use crate::sources::spectral::Spectrum;
use crate::sources::{SourceMode, SourceSnapshot};

fn bank() -> SampleBank {
    let wave = (0..8192)
        .map(|frame| (TAU * frame as f64 / 100.0).sin() as f32)
        .collect();
    let zone = SampleZone::new(
        SampleZoneSpec {
            root_key: 69,
            sample_rate: 48_000.0,
            ..Default::default()
        },
        wave,
    )
    .unwrap();
    SampleBank::new(vec![zone]).unwrap()
}

fn render_source(mode: SourceMode, sources: &SourceSnapshot) -> Vec<f32> {
    let table = factory_table();
    let spectrum = Spectrum::from_table(&table);
    let mut settings = Settings::default();
    settings.sources[0].mode = mode;
    settings.sources[0].looping = true;
    settings.position = 0.7;
    settings.matrix.envelopes[0] = matrix::Adsr {
        attack: 0.001,
        decay: 0.001,
        sustain: 1.0,
        ..Default::default()
    };
    let mut synth = Synth::default();
    synth.note_on(
        Note {
            channel: 0,
            key: 69,
            id: Some(1),
        },
        1.0,
        &settings,
        |_| {},
    );
    let (mut left, mut right) = (vec![0.0; 8192], vec![0.0; 8192]);
    synth.render(
        RenderContext {
            spectra: [Some(&spectrum); 3],
            sources: Some(sources),
            tables: [&table; 3],
            settings: &settings,
            rate: 48_000.0,
            noise_scale: 1.0,
            tempo_bpm: 120.0,
        },
        (&mut left, &mut right),
        |_| {},
    );
    left
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
}

#[test]
fn alternate_modes_render_audio_through_the_voice() {
    let mut sources = SourceSnapshot::default();
    sources.banks[0] = bank();
    for mode in [
        SourceMode::Sample,
        SourceMode::Multisample,
        SourceMode::Granular,
        SourceMode::Spectral,
    ] {
        let audio = render_source(mode, &sources);
        assert!(audio.iter().all(|sample| sample.is_finite()), "{mode:?}");
        assert!(rms(&audio[2048..]) > 0.001, "{mode:?} is silent");
    }
}

#[test]
fn multisample_uses_the_zone_for_the_played_key() {
    let silent = SampleZone::new(
        SampleZoneSpec {
            key_high: 60,
            root_key: 60,
            sample_rate: 48_000.0,
            ..Default::default()
        },
        vec![0.0; 8192],
    )
    .unwrap();
    let mut sources = SourceSnapshot::default();
    sources.banks[0] = SampleBank::new(vec![
        silent,
        bank().zones()[0].with_mapping(61, 127, 69).unwrap(),
    ])
    .unwrap();
    let single = render_source(SourceMode::Sample, &sources);
    let mapped = render_source(SourceMode::Multisample, &sources);
    assert!(rms(&single[2048..]) < 1e-6);
    assert!(rms(&mapped[2048..]) > 0.001);
}

#[test]
fn legato_reselects_the_zone_when_crossing_a_key_range() {
    let silent = SampleZone::new(
        SampleZoneSpec {
            key_high: 60,
            root_key: 60,
            sample_rate: 48_000.0,
            ..Default::default()
        },
        vec![0.0; 8192],
    )
    .unwrap();
    let mut sources = SourceSnapshot::default();
    sources.banks[0] = SampleBank::new(vec![
        silent,
        bank().zones()[0].with_mapping(61, 127, 69).unwrap(),
    ])
    .unwrap();
    let table = factory_table();
    let mut settings = Settings {
        voice_mode: VoiceMode::Legato,
        ..Default::default()
    };
    settings.sources[0].mode = SourceMode::Multisample;
    settings.sources[0].looping = true;
    settings.matrix.envelopes[0] = matrix::Adsr {
        attack: 0.001,
        decay: 0.001,
        sustain: 1.0,
        ..Default::default()
    };
    let context = RenderContext {
        spectra: [None; 3],
        sources: Some(&sources),
        tables: [&table; 3],
        settings: &settings,
        rate: 48_000.0,
        noise_scale: 1.0,
        tempo_bpm: 120.0,
    };
    let low = Note {
        channel: 0,
        key: 55,
        id: Some(1),
    };
    let high = Note {
        channel: 0,
        key: 69,
        id: Some(2),
    };
    let mut synth = Synth::default();
    let (mut left, mut right) = ([0.0; 2048], [0.0; 2048]);
    synth.note_on(low, 1.0, &settings, |_| {});
    synth.render(context, (&mut left, &mut right), |_| {});
    assert!(rms(&left[512..]) < 1e-6);
    synth.note_on(high, 1.0, &settings, |_| {});
    left.fill(0.0);
    right.fill(0.0);
    synth.render(context, (&mut left, &mut right), |_| {});
    assert!(rms(&left[512..]) > 0.001);
    synth.note_off(high, false, &settings, |_| {});
    left.fill(0.0);
    right.fill(0.0);
    synth.render(context, (&mut left, &mut right), |_| {});
    assert!(rms(&left[512..]) < 1e-6);
}
