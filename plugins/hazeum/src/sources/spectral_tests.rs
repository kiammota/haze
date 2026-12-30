// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn table(harmonic: usize) -> Wavetable {
    let frame: Vec<_> = (0..TABLE_SIZE)
        .map(|i| (TAU * harmonic as f64 * i as f64 / TABLE_SIZE as f64).sin() as f32)
        .collect();
    Wavetable::from_frames(&[&frame]).unwrap()
}

fn render(
    spectrum: &Spectrum,
    settings: SpectralSettings,
    frequency: f64,
    rate: f64,
) -> Vec<[f32; 2]> {
    let mut voice = SpectralVoice::default();
    let mut frame = SpectralFrame::default();
    frame.update(spectrum, settings);
    (0..256)
        .map(|_| {
            let sample = voice.next_prepared(&frame, frequency, rate, settings);
            frame.advance();
            sample
        })
        .collect()
}

#[test]
fn resynthesis_preserves_the_source_harmonic_and_stereo_center() {
    let spectrum = Spectrum::from_table(&table(3));
    let samples = render(&spectrum, SpectralSettings::default(), 100.0, 48_000.0);
    for (i, [left, right]) in samples.iter().copied().enumerate() {
        let expected = (TAU * 3.0 * i as f64 * 100.0 / 48_000.0).sin() as f32;
        assert!((left - expected).abs() < 2e-4);
        assert_eq!(left, right);
    }
}

#[test]
fn frame_morph_and_spectral_controls_change_the_signal() {
    let first: Vec<_> = (0..TABLE_SIZE)
        .map(|i| (TAU * i as f64 / TABLE_SIZE as f64).sin() as f32)
        .collect();
    let second: Vec<_> = (0..TABLE_SIZE)
        .map(|i| (TAU * 4.0 * i as f64 / TABLE_SIZE as f64).sin() as f32)
        .collect();
    let spectrum = Spectrum::from_table(&Wavetable::from_frames(&[&first, &second]).unwrap());
    let neutral = render(&spectrum, SpectralSettings::default(), 440.0, 48_000.0);
    let morphed = render(
        &spectrum,
        SpectralSettings {
            position: 0.5,
            ..Default::default()
        },
        440.0,
        48_000.0,
    );
    let tilted = render(
        &spectrum,
        SpectralSettings {
            position: 1.0,
            tilt: -1.0,
            ..Default::default()
        },
        440.0,
        48_000.0,
    );
    let original = render(
        &spectrum,
        SpectralSettings {
            position: 1.0,
            ..Default::default()
        },
        440.0,
        48_000.0,
    );
    let warped = render(
        &spectrum,
        SpectralSettings {
            position: 1.0,
            warp: 1.0,
            ..Default::default()
        },
        440.0,
        48_000.0,
    );
    assert_ne!(neutral, morphed);
    assert_ne!(morphed, tilted);
    assert_ne!(original, warped);
}

#[test]
fn width_and_phase_are_audible_and_nonfinite_inputs_stay_silent() {
    let spectrum = Spectrum::from_table(&table(1));
    let wide = render(
        &spectrum,
        SpectralSettings {
            width: 1.0,
            phase: 0.25,
            ..Default::default()
        },
        440.0,
        48_000.0,
    );
    assert!(wide.iter().any(|[l, r]| (l - r).abs() > 0.01));
    assert!(wide[0][0] > 0.9);
    let mut voice = SpectralVoice::default();
    let mut frame = SpectralFrame::default();
    frame.update(&spectrum, Default::default());
    assert_eq!(
        voice.next_prepared(&frame, f64::NAN, 48_000.0, Default::default()),
        [0.0; 2]
    );
    assert_eq!(
        voice.next_prepared(&frame, 440.0, 0.0, Default::default()),
        [0.0; 2]
    );
    assert!(
        voice
            .next_prepared(&frame, 440.0, 48_000.0, Default::default())
            .iter()
            .all(|sample| sample.abs() < 1e-6)
    );
}

#[test]
fn harmonics_above_nyquist_are_removed() {
    let spectrum = Spectrum::from_table(&table(4));
    let samples = render(&spectrum, Default::default(), 4_000.0, 24_000.0);
    assert!(
        samples
            .iter()
            .all(|[l, r]| l.abs() < 1e-5 && r.abs() < 1e-5)
    );
}

#[test]
fn replacing_the_source_invalidates_the_voice_cache() {
    let a = Spectrum::from_table(&table(1));
    let b = Spectrum::from_table(&table(2));
    let mut frame = SpectralFrame::default();
    frame.update(&a, Default::default());
    frame.update(&b, Default::default());
    assert_eq!(frame.key.unwrap().fingerprint, b.fingerprint);
    assert_eq!(frame.mix, 0.0);
    for _ in 0..TRANSITION_SAMPLES {
        frame.advance();
    }
    assert_eq!(frame.mix, 1.0);
}
