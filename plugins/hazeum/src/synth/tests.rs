// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn settings() -> Settings {
    let mut settings = Settings {
        detune: 20.0,
        spread: 1.0,
        ..Settings::default()
    };
    settings.matrix.envelopes[0] = matrix::Adsr {
        attack: 0.001,
        decay: 0.001,
        sustain: 1.0,
        release: 0.01,
        ..matrix::Adsr::default()
    };
    settings
}

fn render(
    synth: &mut Synth,
    table: &Wavetable,
    settings: &Settings,
    rate: f64,
    left: &mut [f32],
    right: &mut [f32],
    ended: impl FnMut(Note),
) {
    synth.render(
        RenderContext {
            spectra: [None; 3],
            sources: None,
            tables: [table; 3],
            settings,
            rate,
            noise_scale: 1.0,
            tempo_bpm: 120.0,
        },
        (left, right),
        ended,
    );
}

#[test]
fn note_release_ends_and_leaves_silence() {
    let table = factory_table();
    let mut synth = Synth::default();
    let note = Note {
        channel: 0,
        key: 69,
        id: Some(1),
    };
    synth.note_on(note, 1.0, &settings(), |_| {});
    let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
    render(
        &mut synth,
        &table,
        &settings(),
        48000.0,
        &mut l,
        &mut r,
        |_| {},
    );
    assert!(l.iter().any(|x| x.abs() > 0.1));
    assert_eq!(l, r);
    synth.note_off(note, false, &settings(), |_| {});
    l.fill(0.0);
    r.fill(0.0);
    let mut ended = Vec::new();
    render(
        &mut synth,
        &table,
        &settings(),
        48000.0,
        &mut l,
        &mut r,
        |n| ended.push(n),
    );
    assert_eq!(ended, [note]);
    assert!(!synth.active());
    assert!(l[500..].iter().all(|x| *x == 0.0));
}

#[test]
fn filter_changes_the_running_voice_without_retriggering() {
    let table = factory_table();
    let mut synth = Synth::default();
    let note = Note {
        channel: 0,
        key: 69,
        id: Some(1),
    };
    let mut s = settings();
    synth.note_on(note, 1.0, &s, |_| {});
    let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
    let rms =
        |v: &[f32]| (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
    let dry = rms(&l[12000..]);
    s.filter.filters[0].mode = crate::filter::Mode::LowPass;
    s.filter.filters[0].cutoff = 80.0;
    l.fill(0.0);
    r.fill(0.0);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
    let filtered = rms(&l[12000..]);
    assert!(filtered < dry * 0.04, "{filtered} vs {dry}");
    assert!(synth.active());
    assert_eq!(l, r);
}

#[test]
fn ring_modulation_changes_the_rendered_spectrum_and_can_be_disabled_live() {
    let table = factory_table();
    let mut synth = Synth::default();
    let mut s = settings();
    let note = Note {
        channel: 0,
        key: 69,
        id: Some(1),
    };
    synth.note_on(note, 1.0, &s, |_| {});
    let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
    let magnitude = |samples: &[f32], hz: f64| {
        let (re, im) = samples
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(re, im), (i, &v)| {
                let p = TAU * hz * i as f64 / 48000.0;
                (re + f64::from(v) * p.cos(), im + f64::from(v) * p.sin())
            });
        re.hypot(im) / samples.len() as f64
    };
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
    let dry = magnitude(&l[12000..], 440.0);
    s.modulation = modulation::Settings {
        mode: modulation::Mode::Ring,
        depth: 1.0,
        ..Default::default()
    };
    l.fill(0.0);
    r.fill(0.0);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
    let fundamental = magnitude(&l[12000..], 440.0);
    let octave = magnitude(&l[12000..], 880.0);
    assert!(fundamental < dry * 0.01, "{fundamental} vs {dry}");
    assert!(octave > dry * 0.4, "{octave} vs {dry}");
    s.modulation.mode = modulation::Mode::Off;
    l.fill(0.0);
    r.fill(0.0);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
    assert!((magnitude(&l[12000..], 440.0) - dry).abs() < dry * 0.01);
    assert!(synth.active());
}

#[test]
fn phase_warp_and_modulation_remain_finite_on_high_notes() {
    let table = factory_table();
    let mut synth = Synth::default();
    let s = Settings {
        unison: 4,
        modulation: modulation::Settings {
            mode: modulation::Mode::Frequency,
            ratio: 8.0,
            depth: 1.0,
            warp: modulation::Warp::Fold,
            amount: 1.0,
        },
        ..settings()
    };
    synth.note_on(
        Note {
            channel: 0,
            key: 127,
            id: None,
        },
        1.0,
        &s,
        |_| {},
    );
    let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
    render(&mut synth, &table, &s, 8000.0, &mut l, &mut r, |_| {});
    assert!(l.iter().chain(&r).all(|v| v.is_finite()));
}

#[test]
fn low_tuned_oscillators_reject_harmonics_that_modulate_above_nyquist() {
    // The voice base is A6 (1760 Hz), while B/C are four octaves lower.
    // The shared phase modulator still runs at 3520 Hz. A fourth-harmonic
    // table therefore has strong sidebands beyond the 48 kHz Nyquist.
    let wave: Vec<f32> = (0..TABLE_SIZE)
        .map(|i| (TAU * 4.0 * i as f64 / TABLE_SIZE as f64).sin() as f32)
        .collect();
    let table = Wavetable::from_frames(&[&wave]).unwrap();
    let magnitude = |samples: &[f32], hz: f64| {
        let (re, im) = samples
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(re, im), (i, &v)| {
                let p = TAU * hz * i as f64 / 48000.0;
                (re + f64::from(v) * p.cos(), im + f64::from(v) * p.sin())
            });
        re.hypot(im) / samples.len() as f64
    };
    for oscillator in [1, 2] {
        let mut s = settings();
        s.osc_a.enabled = false;
        let low = if oscillator == 1 {
            &mut s.osc_b
        } else {
            &mut s.osc_c
        };
        low.enabled = true;
        low.octave = -4;
        low.level = 1.0;
        let mut synth = Synth::default();
        synth.note_on(
            Note {
                channel: 0,
                key: 93,
                id: None,
            },
            1.0,
            &s,
            |_| {},
        );
        let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        assert!(
            magnitude(&l[12000..], 440.0) > 0.05,
            "dry oscillator {oscillator} is inaudible"
        );

        s.modulation = modulation::Settings {
            mode: modulation::Mode::Phase,
            ratio: 2.0,
            depth: 1.0,
            ..Default::default()
        };
        l.fill(0.0);
        r.fill(0.0);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        // The seventh upper sideband is 25080 Hz and folds to 22920 Hz.
        let alias = magnitude(&l[12000..], 22920.0);
        assert!(alias < 1e-5, "oscillator {oscillator} aliases at {alias}");
    }
}

#[test]
fn matrix_routes_pitch_and_pan_to_the_running_voice() {
    use crate::matrix::{Route, Source, Target};
    let table = factory_table();
    let mut synth = Synth::default();
    let mut s = settings();
    let note = Note {
        channel: 0,
        key: 69,
        id: Some(1),
    };
    synth.note_on(note, 1.0, &s, |_| {});
    let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
    s.matrix.routes[0] = Route {
        source: Source::Velocity,
        target: Target::Pitch,
        amount: 1.0,
        ..Default::default()
    };
    s.matrix.routes[1] = Route {
        source: Source::Velocity,
        target: Target::Pan,
        amount: 1.0,
        ..Default::default()
    };
    l.fill(0.0);
    r.fill(0.0);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
    let magnitude = |samples: &[f32], hz: f64| {
        let (re, im) = samples
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(re, im), (i, &v)| {
                let p = TAU * hz * i as f64 / 48000.0;
                (re + f64::from(v) * p.cos(), im + f64::from(v) * p.sin())
            });
        re.hypot(im) / samples.len() as f64
    };
    let octave = magnitude(&r[12000..], 880.0);
    assert!(octave > 0.07, "{octave}");
    assert!(magnitude(&r[12000..], 440.0) < octave * 0.01);
    assert!(l[12000..].iter().all(|x| x.abs() < 1e-5));
    assert!(synth.active());
}

#[test]
fn lfo_modulates_rendered_level_and_stops_smoothly() {
    use crate::matrix::{Route, Source, Target};
    let table = factory_table();
    let mut synth = Synth::default();
    let mut s = settings();
    s.matrix.lfos[0].rate = matrix::LfoRate::Hz(5.0);
    s.matrix.routes[0] = Route {
        source: Source::Lfo1,
        target: Target::Level,
        amount: 0.9,
        ..Default::default()
    };
    synth.note_on(
        Note {
            channel: 0,
            key: 69,
            id: None,
        },
        1.0,
        &s,
        |_| {},
    );
    let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
    let rms =
        |v: &[f32]| (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
    let quiet = rms(&l[7100..8100]);
    let loud = rms(&l[2300..3300]);
    assert!(loud > quiet * 5.0, "{loud} vs {quiet}");
    s.matrix.routes[0] = Route::default();
    l.fill(0.0);
    r.fill(0.0);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
    let steady = rms(&l[12000..]);
    assert!((steady - 0.2 / 2.0_f64.sqrt()).abs() < 0.002, "{steady}");
}

#[test]
fn legato_keeps_the_envelope_and_returns_to_the_previous_held_note() {
    let table = factory_table();
    let mut synth = Synth::default();
    let s = Settings {
        voice_mode: VoiceMode::Legato,
        ..settings()
    };
    let a = Note {
        channel: 0,
        key: 60,
        id: Some(1),
    };
    let b = Note {
        channel: 0,
        key: 67,
        id: Some(2),
    };
    let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
    let mut ended = Vec::new();
    synth.note_on(a, 1.0, &s, |n| ended.push(n));
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |n| {
        ended.push(n)
    });
    let i = synth.mono.unwrap();
    let phase = synth.voices[i].oscillators[0].phases[0];
    let level = synth.voices[i].envelopes[0].level();
    synth.note_on(b, 1.0, &s, |n| ended.push(n));
    assert_eq!(synth.voices[i].oscillators[0].phases[0], phase);
    assert_eq!(synth.voices[i].envelopes[0].level(), level);
    l.fill(0.0);
    r.fill(0.0);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |n| {
        ended.push(n)
    });
    assert!(l.iter().any(|v| v.abs() > 0.1));
    synth.note_off(b, false, &s, |n| ended.push(n));
    assert_eq!(ended, [b]);
    assert_eq!(synth.voices[i].note, Some(a));
    synth.note_off(a, false, &s, |n| ended.push(n));
    l.fill(0.0);
    r.fill(0.0);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |n| {
        ended.push(n)
    });
    assert_eq!(ended, [b, a]);
    assert!(!synth.active());
    assert!(l[600..].iter().all(|v| *v == 0.0));
}

#[test]
fn mono_retriggers_and_portamento_reaches_the_expected_pitch() {
    let table = factory_table();
    let mut synth = Synth::default();
    let s = Settings {
        voice_mode: VoiceMode::Mono,
        glide: 0.05,
        ..settings()
    };
    let a = Note {
        channel: 0,
        key: 60,
        id: Some(1),
    };
    let b = Note {
        channel: 0,
        key: 72,
        id: Some(2),
    };
    synth.note_on(a, 1.0, &s, |_| {});
    let (mut l, mut r) = (vec![0.0; 2400], vec![0.0; 2400]);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
    let i = synth.mono.unwrap();
    synth.note_on(b, 1.0, &s, |_| {});
    assert_eq!(synth.voices[i].envelopes[0].level(), 1.0);
    assert_eq!(synth.voices[i].pitch, 60.0);
    l.fill(0.0);
    r.fill(0.0);
    render(
        &mut synth,
        &table,
        &s,
        48000.0,
        &mut l[..1200],
        &mut r[..1200],
        |_| {},
    );
    assert!((synth.voices[i].pitch - 66.0).abs() < 1e-6);
    render(
        &mut synth,
        &table,
        &s,
        48000.0,
        &mut l[1200..],
        &mut r[1200..],
        |_| {},
    );
    assert!((synth.voices[i].pitch - 72.0).abs() < 1e-5);
    let crossings = l[1800..]
        .windows(2)
        .filter(|p| p[0] <= 0.0 && p[1] > 0.0)
        .count();
    assert!((5..=7).contains(&crossings), "{crossings}");
}

#[test]
fn releasing_a_suppressed_note_does_not_reactivate_it() {
    let table = factory_table();
    let mut synth = Synth::default();
    let s = Settings {
        voice_mode: VoiceMode::Legato,
        ..settings()
    };
    let a = Note {
        channel: 0,
        key: 60,
        id: Some(1),
    };
    let b = Note {
        channel: 0,
        key: 64,
        id: Some(2),
    };
    let mut ended = Vec::new();
    synth.note_on(a, 1.0, &s, |n| ended.push(n));
    synth.note_on(b, 1.0, &s, |n| ended.push(n));
    synth.note_off(a, false, &s, |n| ended.push(n));
    assert_eq!(ended, [a]);
    synth.note_off(b, false, &s, |n| ended.push(n));
    let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |n| {
        ended.push(n)
    });
    assert_eq!(ended, [a, b]);
    assert!(!synth.active());
    assert!(l.iter().all(|v| *v == 0.0));
}

#[test]
fn switching_voice_modes_preserves_held_notes_and_reports_terminated_notes() {
    let table = factory_table();
    let mut synth = Synth::default();
    let poly = settings();
    let mono = Settings {
        voice_mode: VoiceMode::Legato,
        ..poly
    };
    let a = Note {
        channel: 0,
        key: 60,
        id: Some(1),
    };
    let b = Note {
        channel: 0,
        key: 64,
        id: Some(2),
    };
    let c = Note {
        channel: 1,
        key: 67,
        id: Some(3),
    };
    let mut ended = Vec::new();
    for note in [a, b, c] {
        synth.note_on(note, 1.0, &poly, |n| ended.push(n));
    }
    let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
    render(&mut synth, &table, &mono, 48000.0, &mut l, &mut r, |n| {
        ended.push(n)
    });
    assert!(ended.is_empty());
    assert_eq!(synth.voices.iter().filter(|v| v.note.is_some()).count(), 1);
    synth.note_off(c, false, &mono, |n| ended.push(n));
    assert_eq!(ended, [c]);
    assert_eq!(synth.voices[synth.mono.unwrap()].note, Some(b));
    synth.set_mode(VoiceMode::Poly, |n| ended.push(n));
    assert_eq!(ended, [c, a]);
    synth.note_off(b, false, &poly, |n| ended.push(n));
    l.fill(0.0);
    r.fill(0.0);
    render(&mut synth, &table, &poly, 48000.0, &mut l, &mut r, |n| {
        ended.push(n)
    });
    assert_eq!(ended, [c, a, b]);
    assert!(!synth.active());
}

#[test]
fn unison_spreads_stereo_and_channels_release_independently() {
    let table = factory_table();
    let mut synth = Synth::default();
    let a = Note {
        channel: 0,
        key: 60,
        id: Some(3),
    };
    let b = Note {
        channel: 1,
        key: 60,
        id: Some(3),
    };
    let s = Settings {
        unison: 3,
        ..settings()
    };
    synth.note_on(a, 1.0, &s, |_| {});
    synth.note_on(b, 1.0, &s, |_| {});
    synth.all_off(0, true, &s, |_| {});
    let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
    let mut ended = Vec::new();
    render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |n| {
        ended.push(n)
    });
    assert_eq!(ended, [a]);
    assert!(synth.active());
    assert!(l.iter().zip(r).any(|(l, r)| (*l - r).abs() > 0.01));
}
