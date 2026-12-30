// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::f32::consts::TAU;

use super::*;

fn hard() -> Settings {
    Settings {
        aggressive: false,
        mask: 0xfff,
        bypass: 0,
        retune_ms: 0.0,
        humanize: 0.0,
        flex: 0.0,
        formant: 0.0,
        preserve: true,
        transpose: 0.0,
        register: 0,
        minimum_hz: 55.0,
        tracking: 0.55,
        vibrato: 0.0,
        mix: 1.0,
        reference: 440.0,
    }
}

fn midi(hz: f32) -> f32 {
    69.0 + 12.0 * (hz / 440.0).log2()
}
fn hz(note: f32) -> f32 {
    440.0 * ((note - 69.0) / 12.0).exp2()
}

/// Independent fundamental measurement from the rendered audio. Refines a known peak by
/// projecting against quadrature sinusoids with a Hann window.
fn amplitude(samples: &[f32], rate: f32, freq: f32) -> f32 {
    let mut phase = 0.0f64;
    let mut real = 0.0;
    let mut imaginary = 0.0;
    for (i, &sample) in samples.iter().enumerate() {
        let frame =
            f64::from(sample) * (1.0 - (f64::from(TAU) * i as f64 / samples.len() as f64).cos());
        let (sin, cos) = phase.sin_cos();
        real += frame * cos;
        imaginary += frame * sin;
        phase += f64::from(TAU) * f64::from(freq) / f64::from(rate);
    }
    (real.hypot(imaginary) / samples.len() as f64 * 2.0) as f32
}

fn peak(samples: &[f32], rate: f32, expected: f32) -> f32 {
    (-45..=45)
        .map(|cents| expected * (cents as f32 / 1200.0).exp2())
        .max_by(|a, b| amplitude(samples, rate, *a).total_cmp(&amplitude(samples, rate, *b)))
        .unwrap()
}

#[test]
fn resolves_and_corrects_notes_in_rendered_audio_at_multiple_rates() {
    for (rate, target, detune) in [
        (44100.0, 45.0, 0.35),
        (48000.0, 57.0, -0.36),
        (96000.0, 69.0, 0.39),
    ] {
        let mut tune = Tune::new(rate);
        let mut output = Vec::new();
        let mut error = 0.0f32;
        let mut measured = 0;
        let input_note = target + detune;
        let input_hz = hz(input_note);
        let started = std::time::Instant::now();
        for i in 0..rate as usize {
            let phase = TAU * i as f32 / rate * input_hz;
            let x = phase.sin() * 0.35 + (phase * 2.0).sin() * 0.1 + (phase * 3.0).cos() * 0.06;
            let (frame, m) = tune.process([x, x], hard(), None);
            if i > rate as usize / 8 {
                output.push(frame[0]);
                if let Some(m) = m {
                    measured += 1;
                    error = error.max((m.input - input_note).abs() * 100.0);
                }
            }
        }
        let elapsed = started.elapsed();
        let corrected_hz = peak(&output, rate, hz(target));
        let correction_error = (midi(corrected_hz) - target).abs() * 100.0;
        eprintln!(
            "{rate:.0} Hz: F0 max {error:.2} cents across {measured} hops, output {correction_error:.2} cents, DSP {:.1} ms / audio second",
            elapsed.as_secs_f64() * 1000.0
        );
        assert!(measured > 200);
        assert!(error < 6.0);
        assert!(correction_error < 7.0);
        assert!(amplitude(&output, rate, corrected_hz) > 0.22);
    }
}

#[test]
fn latency_and_unvoiced_material_match_the_delayed_dry_signal() {
    let rate = 48000.0;
    let mut tune = Tune::new(rate);
    let latency = tune.latency();
    let mut seed = 731u32;
    let mut input = Vec::new();
    let mut voiced = 0;
    let mut error = 0.0f32;
    let settings = Settings {
        transpose: 7.0,
        ..hard()
    };
    for i in 0..rate as usize {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let x = if i == 0 {
            0.9
        } else {
            (seed as i32 as f32 / i32::MAX as f32) * 0.13
        };
        input.push(x);
        let (frame, pitch) = tune.process([x, -x * 0.9], settings, None);
        voiced += pitch.is_some_and(|p| p.input > 0.0) as usize;
        let reference = i.checked_sub(latency).map_or(0.0, |j| input[j]);
        error = error.max((frame[0] - reference).abs());
    }
    eprintln!("Impulse delay {latency} samples, noise voiced hops {voiced}, dry error {error}");
    assert_eq!(latency, 1680);
    assert_eq!(voiced, 0);
    assert_eq!(error, 0.0);
}

#[test]
fn target_selection_respects_scale_reference_transpose_and_midi() {
    assert_eq!(note_mask(2, 1, 0xfff), 0xad6);
    assert_eq!(nearest(60.2, 1 << 7), Some(55.0));
    let rate = 48000.0;
    let mut tune = Tune::new(rate);
    let settings = Settings {
        reference: 444.0,
        transpose: 2.0,
        ..hard()
    };
    let pitch = (0..12000)
        .filter_map(|i| {
            let sample = (TAU * 444.0 * i as f32 / rate).sin() * 0.4;
            tune.process([sample; 2], settings, Some(66.0)).1
        })
        .last()
        .unwrap();
    assert!((pitch.input - 69.0).abs() < 0.1);
    assert!((pitch.output - 68.0).abs() < 0.001);
}

#[test]
fn vowel_spectrum_preserves_its_first_resonance_during_transpose() {
    let rate = 48000.0;
    let f0 = 120.0;
    let mut preserve = Tune::new(rate);
    let mut shift = Tune::new(rate);
    let mut kept = Vec::new();
    let mut moved = Vec::new();
    let settings = Settings {
        mask: 0,
        transpose: 5.0,
        ..hard()
    };
    let harmonics: Vec<_> = (1..=18)
        .map(|harmonic| {
            let frequency = harmonic as f32 * f0;
            let resonance = (-0.5 * ((frequency - 720.0) / 110.0).powi(2)).exp();
            (frequency, 0.23 * resonance + 0.06 / harmonic as f32)
        })
        .collect();
    for i in 0..24000 {
        let t = i as f32 / rate;
        let dry = harmonics
            .iter()
            .map(|&(f, a)| a * (TAU * f * t).sin())
            .sum();
        let (a, _) = preserve.process([dry; 2], settings, None);
        let (b, _) = shift.process(
            [dry; 2],
            Settings {
                preserve: false,
                ..settings
            },
            None,
        );
        if i > 8000 {
            kept.push(a[0]);
            moved.push(b[0]);
        }
    }
    let shifted_f0 = f0 * (5.0f32 / 12.0).exp2();
    let formant = |samples: &[f32]| {
        (2..=10)
            .map(|i| i as f32 * shifted_f0)
            .max_by(|a, b| amplitude(samples, rate, *a).total_cmp(&amplitude(samples, rate, *b)))
            .unwrap()
    };
    let (preserved, shifted) = (formant(&kept), formant(&moved));
    eprintln!(
        "First resonance: input 720 Hz, preserved {preserved:.1} Hz, preservation off {shifted:.1} Hz"
    );
    assert!((preserved - 720.0).abs() < 100.0);
    assert!(shifted - preserved > 100.0);
}

/// A change in formant ratio can widen the next grain after its leading edge
/// has already passed. The output must enter that grain continuously.
#[test]
fn formant_automation_has_no_sample_discontinuities_at_any_buffer_size() {
    fn render(rate: f32, block: usize) -> Vec<f32> {
        let mut tune = Tune::new(rate);
        let mut output = vec![0.0; (rate * 0.8) as usize];
        let mut i = 0usize;
        let mut phase = 0.0f64;
        for chunk in output.chunks_mut(block) {
            for out in chunk {
                let t = i as f64 / f64::from(rate);
                let hz = 220.0 * (0.1 * (std::f64::consts::TAU * 6.0 * t).sin()).exp();
                phase += std::f64::consts::TAU * hz / f64::from(rate);
                let x = (0.35 * phase.sin()
                    + 0.10 * (2.0 * phase).sin()
                    + 0.06 * (3.0 * phase).cos()) as f32;
                let formant = if ((t * 5.0) as usize).is_multiple_of(2) {
                    12.0
                } else {
                    -12.0
                };
                *out = tune.process([x; 2], Settings { formant, ..hard() }, None).0[0];
                i += 1;
            }
        }
        output
    }
    for rate in [44100.0, 48000.0, 96000.0] {
        let reference = render(rate, 64);
        for size in [127, 512, 1024] {
            assert_eq!(reference, render(rate, size), "rate {rate}, buffer {size}");
        }
        let start = (rate * 0.15) as usize;
        let max_curvature = reference[start..]
            .windows(3)
            .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_curvature < 0.025,
            "rate {rate}: discontinuity {max_curvature}"
        );
    }
}

#[test]
fn aggressive_mode_removes_vibrato_from_the_rendered_signal() {
    let rate = 48000.0;
    let mut natural = Tune::new(rate);
    let mut aggressive = Tune::new(rate);
    let settings = Settings {
        vibrato: 1.0,
        humanize: 1.0,
        flex: 0.8,
        ..hard()
    };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut phase = 0.0f64;
    let mut aggressive_error = 0.0_f32;
    for i in 0..48000 {
        let t = i as f64 / f64::from(rate);
        let frequency = 440.0 * (0.3 * (f64::from(TAU) * 5.0 * t).sin() / 12.0).exp2();
        phase += f64::from(TAU) * frequency / f64::from(rate);
        let x = phase.sin() as f32 * 0.4;
        let (n, _) = natural.process([x; 2], settings, None);
        let (h, pitch) = aggressive.process(
            [x; 2],
            Settings {
                aggressive: true,
                ..settings
            },
            None,
        );
        if i >= 24000 {
            a.push(n[0]);
            b.push(h[0]);
            if let Some(pitch) = pitch {
                aggressive_error = aggressive_error.max((pitch.output - 69.0).abs());
            }
        }
    }
    let natural_carrier = amplitude(&a, rate, 440.0);
    let aggressive_carrier = amplitude(&b, rate, 440.0);
    assert!(aggressive_error < 0.001);
    assert!(
        aggressive_carrier > 0.25 && aggressive_carrier > natural_carrier * 1.25,
        "natural {natural_carrier}, aggressive {aggressive_carrier}"
    );
}

#[test]
fn correction_mode_automation_remains_continuous() {
    let rate = 48000.0;
    let mut tune = Tune::new(rate);
    let mut output = Vec::new();
    for i in 0..48000 {
        let phase = TAU * 455.0 * i as f32 / rate;
        let x = phase.sin() * 0.3;
        let settings = Settings {
            aggressive: (i / 3000) % 2 == 0,
            retune_ms: 35.0,
            humanize: 0.8,
            vibrato: 0.7,
            ..hard()
        };
        output.push(tune.process([x; 2], settings, None).0[0]);
    }
    let max_curvature = output[12000..]
        .windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        max_curvature < 0.02,
        "mode transition curvature {max_curvature}"
    );
}

#[test]
fn confidence_distinguishes_periodic_audio_from_noise_and_silence() {
    let rate = 48000.0;
    let mut tune = Tune::new(rate);
    let mut seed = 42_u32;
    let mut voiced = Vec::new();
    let mut noise = Vec::new();
    for i in 0..48000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let x = if i < 16000 {
            (TAU * 440.0 * i as f32 / rate).sin() * 0.3
        } else if i < 32000 {
            (seed as i32 as f32 / i32::MAX as f32) * 0.2
        } else {
            0.0
        };
        if let Some(pitch) = tune.process([x; 2], hard(), None).1 {
            assert!((0.0..=1.0).contains(&pitch.confidence));
            if (6000..15000).contains(&i) {
                voiced.push(pitch.confidence);
            } else if (22000..31000).contains(&i) || i > 39000 {
                noise.push(pitch.confidence);
            }
        }
    }
    let average = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    assert!(!voiced.is_empty() && !noise.is_empty());
    assert!(average(&voiced) > 0.95 && average(&noise) < 0.05);
}

#[test]
fn steady_in_tune_voice_does_not_chatter_between_dry_and_psola() {
    for rate in [44100.0, 48000.0, 96000.0] {
        let mut tune = Tune::new(rate);
        let latency = tune.latency();
        let input: Vec<_> = (0..(rate * 0.6) as usize)
            .map(|i| {
                let p = TAU * 440.0 * i as f32 / rate;
                0.75 * p.sin() + 0.15 * (2.0 * p).sin() + 0.05 * (3.0 * p).cos()
            })
            .collect();
        let settings = Settings {
            aggressive: true,
            ..hard()
        };
        let output: Vec<_> = input
            .iter()
            .map(|&x| tune.process([x; 2], settings, None).0[0])
            .collect();
        let start = (rate * 0.25) as usize;
        let error = (start..output.len())
            .map(|i| (output[i] - input[i - latency]).abs())
            .fold(0.0_f32, f32::max);
        eprintln!("{rate} Hz: steady unity error {error}");
        assert!(
            error < 0.001,
            "unity correction modulates the signal: {error}"
        );
    }
}

#[test]
fn overlap_add_preserves_headroom_and_delayed_bypass_at_all_rates() {
    for rate in [22050.0, 44100.0, 48000.0, 96000.0, 192000.0] {
        for level in [0.98, 1.25] {
            let input: Vec<_> = (0..(rate * 0.18) as usize)
                .map(|i| {
                    let phase = TAU * 173.0 * i as f32 / rate;
                    level
                        * (0.75 * phase.sin()
                            + 0.2 * (2.0 * phase).sin()
                            + 0.05 * (3.0 * phase).cos())
                })
                .collect();
            let peak = input.iter().map(|v| v.abs()).fold(0.0_f32, f32::max);
            for transpose in [-12.0, 0.0, 7.0, 12.0] {
                let mut tune = Tune::new(rate);
                let mut bypass = Tune::new(rate);
                let latency = tune.latency();
                let mut out_peak = 0.0_f32;
                let mut difference = 0.0_f32;
                for (i, &x) in input.iter().enumerate() {
                    let y = tune
                        .process(
                            [x, x * 0.7],
                            Settings {
                                transpose,
                                ..hard()
                            },
                            None,
                        )
                        .0;
                    let dry = bypass
                        .process([x, x * 0.7], Settings { mask: 0, ..hard() }, None)
                        .0;
                    let reference = i.checked_sub(latency).map_or(0.0, |j| input[j]);
                    assert_eq!(dry, [reference, reference * 0.7]);
                    assert!(y.iter().all(|v| v.is_finite()));
                    out_peak = out_peak.max(y[0].abs()).max(y[1].abs());
                    difference = difference.max((y[0] - reference).abs());
                }
                assert!(
                    out_peak <= peak + 0.00001,
                    "{rate} Hz, {transpose} st: {out_peak} > {peak}"
                );
                if transpose != 0.0 {
                    assert!(
                        difference > 0.05,
                        "pitch correction did not engage at {rate} Hz"
                    );
                }
            }
        }
    }
}

#[test]
fn pitch_target_and_bypass_transitions_do_not_click() {
    for rate in [44100.0, 48000.0, 96000.0] {
        let mut tune = Tune::new(rate);
        let mut previous = 0.0;
        let mut step = 0.0_f32;
        for i in 0..(rate * 0.6) as usize {
            let phase = TAU * 220.0 * i as f32 / rate;
            let x = 0.75 * phase.sin() + 0.1 * (2.0 * phase).sin();
            let active = (i / (rate * 0.05) as usize).is_multiple_of(2);
            let settings = Settings {
                mask: 0,
                transpose: if active { 12.0 } else { 0.0 },
                ..hard()
            };
            let y = tune.process([x; 2], settings, None).0[0];
            if i > tune.latency() + (rate * 0.05) as usize {
                step = step.max((y - previous).abs());
            }
            previous = y;
        }
        eprintln!("{rate} Hz: target/bypass max sample step {step}");
        assert!(
            step < 0.15,
            "audible target transition at {rate} Hz: {step}"
        );
    }
}

#[test]
fn pitch_glides_across_zero_do_not_switch_between_out_of_phase_paths() {
    for rate in [44100.0, 48000.0, 96000.0] {
        let mut tune = Tune::new(rate);
        let settings = Settings {
            mask: note_mask(0, 1, 0xfff),
            ..hard()
        };
        let mut phase = 0.0f64;
        let mut output = Vec::new();
        for i in 0..(rate * 2.0) as usize {
            let time = i as f64 / f64::from(rate);
            let frequency =
                329.6276 * ((std::f64::consts::TAU * 2.0 * time).sin() * 2.0 / 12.0).exp2();
            phase += std::f64::consts::TAU * frequency / f64::from(rate);
            let blend = (std::f64::consts::TAU * 4.0 * time).sin() * 0.5 + 0.5;
            let x = (0.5 * phase.sin()
                + 0.3 * (2.0 * phase).sin()
                + 0.12 * (3.0 * phase).cos()
                + 0.02 * (4.0 * phase).sin() * blend) as f32;
            output.push(tune.process([x; 2], settings, None).0[0]);
        }
        let start = (rate * 0.15) as usize;
        let curvature = output[start..]
            .windows(3)
            .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
            .fold(0.0_f32, f32::max);
        let limit = 0.012 * (48000.0 / rate).powi(2);
        eprintln!("{rate} Hz glide: maximum sample curvature {curvature}, limit {limit}");
        assert!(
            curvature < limit,
            "phase switching click at {rate} Hz: {curvature}"
        );
    }
}

#[test]
fn bypass_after_pitch_shift_releases_without_a_click() {
    let rate = 48000.0;
    let mut tune = Tune::new(rate);
    let mut output = Vec::new();
    for i in 0..24000 {
        let phase = TAU * 220.0 * i as f32 / rate;
        let x = 0.65 * phase.sin() + 0.15 * (2.0 * phase).sin();
        let settings = Settings {
            mask: 0,
            transpose: if i < 14000 { 7.0 } else { 0.0 },
            ..hard()
        };
        output.push(tune.process([x; 2], settings, None).0[0]);
    }
    let curvature = output[14000..16000]
        .windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0_f32, f32::max);
    eprintln!("Bypass release maximum sample curvature {curvature}");
    assert!(curvature < 0.012, "bypass release click: {curvature}");
}

#[test]
fn isolated_pitch_estimates_do_not_move_the_grain_grid() {
    let mut tune = Tune::new(48000.0);
    let period = |midi: f32| 48000.0 / hz(midi);
    let a = period(57.0);
    let octave = period(69.0);
    assert_eq!(tune.track(Some((a, 0.95))), Some((a, 0.95)));
    assert_eq!(tune.track(Some((octave, 0.8))), Some((a, 0.95)));
    assert_eq!(tune.track(Some((a, 0.95))), Some((a, 0.95)));
    assert_eq!(tune.track(Some((octave, 0.95))), Some((a, 0.95)));
    assert_eq!(tune.track(Some((octave, 0.95))), Some((a, 0.95)));
    assert_eq!(tune.track(Some((octave, 0.95))), Some((octave, 0.95)));
    for _ in 0..3 {
        assert_eq!(tune.track(None), None);
    }
    assert_eq!(tune.track(Some((a, 0.95))), Some((a, 0.95)));
}

#[test]
fn small_explicit_transpose_is_still_rendered() {
    let rate = 48000.0;
    let mut tune = Tune::new(rate);
    let mut input = Vec::new();
    let mut error = 0.0f64;
    let mut count = 0;
    for i in 0..(rate * 1.5) as usize {
        let x = (TAU * 440.0 * i as f32 / rate).sin() * 0.4;
        input.push(x);
        let y = tune
            .process(
                [x; 2],
                Settings {
                    mask: 0,
                    transpose: 0.02,
                    ..hard()
                },
                None,
            )
            .0[0];
        if i > rate as usize {
            error += f64::from(y - input[i - tune.latency()]).powi(2);
            count += 1;
        }
    }
    let rms = (error / f64::from(count)).sqrt();
    assert!(rms > 0.1, "explicit two-cent transpose was bypassed: {rms}");
}

/// Optional real recording: mono, 48 kHz, little-endian float32 PCM. See docs/haze-tune.md.
#[test]
#[ignore = "requires HAZE_TUNE_VOICE_F32 recording"]
fn recorded_voice_preserves_headroom_and_bypass() {
    let path = std::env::var_os("HAZE_TUNE_VOICE_F32").expect("set HAZE_TUNE_VOICE_F32");
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(bytes.len() % 4, 0);
    let mut input: Vec<_> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&v| f32::from_le_bytes(v))
        .collect();
    assert!(input.len() >= 48000 && input.iter().all(|x| x.is_finite()));
    let original_peak = input.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
    assert!(original_peak > 0.0);
    // Stress the processor near full scale without changing its gain settings.
    for sample in &mut input {
        *sample *= 0.95 / original_peak;
    }
    let peak = input.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
    let input_step = input
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0_f32, f32::max);
    let input_curvature = input
        .windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0_f32, f32::max);
    for transpose in [-12.0, 0.0, 7.0, 12.0] {
        let mut tune = Tune::new(48000.0);
        let mut bypass = Tune::new(48000.0);
        let latency = tune.latency();
        let mut out_peak = 0.0_f32;
        let mut step = 0.0_f32;
        let mut previous = 0.0;
        let mut before_previous = 0.0;
        let mut curvature = 0.0_f32;
        let mut voiced = 0;
        let mut difference = 0.0_f32;
        for (i, &x) in input.iter().enumerate() {
            let (frame, pitch) = tune.process(
                [x; 2],
                Settings {
                    transpose,
                    ..hard()
                },
                None,
            );
            let y = frame[0];
            voiced += usize::from(pitch.is_some_and(|p| p.input > 0.0));
            let dry = bypass
                .process([x; 2], Settings { mask: 0, ..hard() }, None)
                .0[0];
            assert_eq!(dry, i.checked_sub(latency).map_or(0.0, |j| input[j]));
            assert!(y.is_finite());
            difference = difference.max((y - dry).abs());
            out_peak = out_peak.max(y.abs());
            step = step.max((y - previous).abs());
            curvature = curvature.max((y - 2.0 * previous + before_previous).abs());
            before_previous = previous;
            previous = y;
        }
        eprintln!(
            "transpose {transpose}: source peak {original_peak}, input/bypass peak {peak}, output peak {out_peak}, input step {input_step}, output step {step}, input curvature {input_curvature}, output curvature {curvature}, voiced hops {voiced}"
        );
        assert!(voiced > 0, "recording has no detected voiced frames");
        if transpose == 7.0 {
            assert!(difference > 0.01, "voice correction did not engage");
        }
        assert!(out_peak <= peak + 0.00001, "unexpected gain or clipping");
    }
}
