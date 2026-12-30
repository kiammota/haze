// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn tone(frame: usize, frequency: f32) -> [f32; 2] {
    let sample = (TAU * frequency * frame as f32 / 8000.0).sin() * 0.3;
    [sample, sample]
}

fn render(settings: Settings, frequency: f32, frames: usize) -> Vec<[f32; 2]> {
    let mut fx = Effects::new(8000.0, settings);
    (0..frames)
        .map(|i| fx.process(tone(i, frequency)))
        .collect()
}

fn rms(frames: &[[f32; 2]]) -> f32 {
    (frames.iter().map(|frame| frame[0] * frame[0]).sum::<f32>() / frames.len() as f32).sqrt()
}

#[test]
fn every_order_round_trips_without_duplicates() {
    let mut seen = [[false; COUNT]; COUNT];
    for index in 0..ORDER_COUNT {
        let order = order_from_index(index);
        let mut present = [false; COUNT];
        for (position, kind) in order.into_iter().enumerate() {
            assert!(!present[kind as usize]);
            present[kind as usize] = true;
            seen[position][kind as usize] = true;
        }
        assert_eq!(order_index(order), index);
    }
    assert!(seen.into_iter().flatten().all(|value| value));
    assert_eq!(order_from_index(-1), Kind::ALL);
    assert_eq!(
        order_from_index(ORDER_COUNT),
        order_from_index(ORDER_COUNT - 1)
    );
    assert_eq!(order_index([Kind::Chorus; COUNT]), 0);
}

#[test]
fn bypass_is_exact_and_reset_removes_delayed_audio() {
    let mut fx = Effects::new(8000.0, Settings::default());
    for i in 0..1000 {
        let x = [i as f32 * 0.001, -0.25];
        assert_eq!(fx.process(x), x);
    }
    assert!(!fx.active());
    let settings = Settings {
        delay_mix: 1.0,
        delay_time: 0.01,
        ..Settings::default()
    };
    fx.reset(settings);
    fx.process([1.0, -1.0]);
    assert!(fx.active());
    fx.reset(settings);
    for _ in 0..200 {
        assert_eq!(fx.process([0.0; 2]), [0.0; 2]);
    }
    assert!(!fx.active());
}

#[test]
fn ping_pong_delay_has_exact_timing_feedback_and_tail() {
    let settings = Settings {
        delay_mix: 1.0,
        delay_time: 0.01,
        delay_feedback: 0.5,
        ping_pong: true,
        ..Settings::default()
    };
    let mut fx = Effects::new(8000.0, settings);
    let output: Vec<_> = (0..4000)
        .map(|i| fx.process(if i == 0 { [1.0, 0.0] } else { [0.0; 2] }))
        .collect();
    for (i, expected) in [(80, [1.0, 0.0]), (160, [0.0, 0.5]), (240, [0.25, 0.0])] {
        for ch in 0..2 {
            assert!(
                (output[i][ch] - expected[ch]).abs() < 1e-5,
                "{i}: {:?}",
                output[i]
            );
        }
    }
    assert!(!fx.active());
}

#[test]
fn chorus_modulates_stereo_and_live_mix_is_smoothed() {
    let settings = Settings {
        chorus_mix: 1.0,
        chorus_rate: 3.0,
        chorus_depth: 1.0,
        ..Settings::default()
    };
    let output = render(settings, 440.0, 8000);
    let difference: f32 = output.iter().map(|frame| (frame[0] - frame[1]).abs()).sum();
    assert!(difference > 50.0, "stereo difference {difference}");
    let mut fx = Effects::new(8000.0, Settings::default());
    fx.set(settings);
    let first = fx.process([1.0, 1.0]);
    assert!(first[0] > 0.98 && first[0] < 1.0, "{first:?}");
}

#[test]
fn distortion_and_order_change_the_signal() {
    let settings = Settings {
        distortion_mix: 1.0,
        distortion_drive: 8.0,
        eq_mix: 1.0,
        eq_low: 12.0,
        eq_mid: -6.0,
        ..Settings::default()
    };
    let mut reverse = Kind::ALL;
    reverse.swap(0, 5);
    let a = render(settings, 120.0, 2000);
    let b = render(
        Settings {
            order: order_index(reverse) as u16,
            ..settings
        },
        120.0,
        2000,
    );
    let difference: f32 = a.iter().zip(b).map(|(x, y)| (x[0] - y[0]).abs()).sum();
    assert!(difference > 10.0, "order difference {difference}");
    let dry = render(Settings::default(), 440.0, 2000);
    let distorted = render(
        Settings {
            distortion_mix: 1.0,
            ..Settings::default()
        },
        440.0,
        2000,
    );
    let difference: f32 = dry
        .iter()
        .zip(distorted)
        .map(|(x, y)| (x[0] - y[0]).abs())
        .sum();
    assert!(difference > 10.0);
}

#[test]
fn live_order_changes_fade_to_dry_and_coalesce() {
    let settings = Settings {
        distortion_mix: 1.0,
        eq_mix: 1.0,
        eq_low: 12.0,
        ..Settings::default()
    };
    let mut first = Kind::ALL;
    first.swap(0, 5);
    let mut latest = Kind::ALL;
    latest.swap(0, 6);
    let first = order_index(first) as u16;
    let latest = order_index(latest) as u16;
    let mut fx = Effects::new(8000.0, settings);
    fx.set(Settings {
        order: first,
        ..settings
    });
    for _ in 0..24 {
        fx.process([0.2, -0.2]);
    }
    assert_eq!(fx.order_index, 0);
    assert!(fx.order_fade > 0.0 && fx.order_fade < 1.0);
    fx.set(Settings {
        order: latest,
        ..settings
    });
    for _ in 0..200 {
        let output = fx.process([0.2, -0.2]);
        assert_ne!(fx.order_index, first);
        if fx.order_index == latest {
            assert_eq!(fx.order_fade, 0.0);
            assert_eq!(output, [0.2, -0.2]);
            break;
        }
    }
    assert_eq!(fx.order_index, latest);
    for _ in 0..200 {
        fx.process([0.2, -0.2]);
    }
    assert_eq!(fx.order_fade, 1.0);
}

#[test]
fn returning_to_current_order_reverses_the_fade() {
    let settings = Settings {
        distortion_mix: 1.0,
        ..Settings::default()
    };
    let mut fx = Effects::new(8000.0, settings);
    fx.set(Settings {
        order: 1,
        ..settings
    });
    for _ in 0..24 {
        fx.process([0.1; 2]);
    }
    fx.set(settings);
    for _ in 0..200 {
        fx.process([0.1; 2]);
        assert_eq!(fx.order_index, 0);
    }
    assert_eq!(fx.order_fade, 1.0);
}

#[test]
fn live_reordering_keeps_delay_history() {
    let settings = Settings {
        delay_mix: 1.0,
        delay_time: 0.05,
        delay_feedback: 0.0,
        ..Settings::default()
    };
    let mut fx = Effects::new(8000.0, settings);
    fx.process([1.0, 0.0]);
    let mut reversed = Kind::ALL;
    reversed.reverse();
    fx.set(Settings {
        order: order_index(reversed) as u16,
        ..settings
    });
    for _ in 1..400 {
        fx.process([0.0; 2]);
    }
    let echo = fx.process([0.0; 2]);
    assert!(
        (echo[0] - 1.0).abs() < 1e-5 && echo[1].abs() < 1e-5,
        "{echo:?}"
    );
}

#[test]
fn phaser_changes_with_depth_rate_and_feedback() {
    let settings = Settings {
        phaser_mix: 0.5,
        phaser_depth: 1.0,
        ..Settings::default()
    };
    let a = render(settings, 440.0, 8000);
    let b = render(
        Settings {
            phaser_rate: 3.0,
            phaser_feedback: -0.5,
            ..settings
        },
        440.0,
        8000,
    );
    let difference: f32 = a
        .iter()
        .zip(b)
        .map(|(x, y)| (x[0] - y[0]).abs() + (x[0] - x[1]).abs())
        .sum();
    assert!(difference > 100.0, "phaser difference {difference}");
}

#[test]
fn reverb_has_a_stereo_tail_and_reset_invalidates_it() {
    let settings = Settings {
        reverb_mix: 1.0,
        reverb_size: 0.8,
        ..Settings::default()
    };
    let mut fx = Effects::new(8000.0, settings);
    let mut peak = [0.0_f32; 2];
    let mut stereo = 0.0;
    for i in 0..8000 {
        let frame = fx.process(if i == 0 { [1.0, 0.0] } else { [0.0; 2] });
        for ch in 0..2 {
            peak[ch] = peak[ch].max(frame[ch].abs());
        }
        stereo += (frame[0] - frame[1]).abs();
        if i == 1 {
            assert!(fx.active());
        }
    }
    assert!(
        peak[0] > 0.05 && peak[1] > 0.05 && stereo > 0.5,
        "{peak:?}, {stereo}"
    );
    fx.reset(settings);
    for _ in 0..1000 {
        assert_eq!(fx.process([0.0; 2]), [0.0; 2]);
    }
    assert!(!fx.active());
}

#[test]
fn eq_bands_and_compression_are_effective() {
    let settings = Settings {
        eq_mix: 1.0,
        eq_low: 12.0,
        eq_mid: 0.0,
        eq_high: -12.0,
        ..Settings::default()
    };
    let low = render(settings, 60.0, 4000);
    let high = render(settings, 3500.0, 4000);
    let dry = render(Settings::default(), 440.0, 4000);
    assert!(rms(&low[1000..]) > rms(&dry[1000..]) * 2.0);
    assert!(rms(&high[1000..]) < rms(&dry[1000..]) * 0.7);
    let compressed = render(
        Settings {
            compressor_mix: 1.0,
            compressor_threshold: -24.0,
            compressor_ratio: 10.0,
            compressor_attack: 0.001,
            ..Settings::default()
        },
        440.0,
        4000,
    );
    assert!(rms(&compressed[1000..]) < rms(&dry[1000..]) * 0.5);
}

#[test]
fn invalid_automation_values_remain_finite() {
    let settings = Settings {
        order: u16::MAX,
        distortion_mix: 2.0,
        distortion_drive: f32::INFINITY,
        chorus_mix: f32::NAN,
        chorus_rate: f32::NEG_INFINITY,
        phaser_mix: 1.0,
        phaser_feedback: 100.0,
        delay_mix: 1.0,
        delay_time: f32::NAN,
        delay_feedback: 100.0,
        reverb_mix: 1.0,
        reverb_size: 100.0,
        reverb_damping: f32::NAN,
        eq_mix: 1.0,
        eq_low: f32::NAN,
        eq_high: 100.0,
        compressor_mix: 1.0,
        compressor_threshold: f32::NAN,
        compressor_ratio: 100.0,
        compressor_attack: 0.0,
        compressor_release: f32::INFINITY,
        ..Settings::default()
    };
    for rate in [f64::NAN, 8000.0, 384000.0] {
        let mut fx = Effects::new(rate, Settings::default());
        fx.set(settings);
        for _ in 0..1000 {
            assert!(
                fx.process([0.1, -0.1])
                    .iter()
                    .all(|sample| sample.is_finite())
            );
        }
    }
}

#[test]
fn extended_order_round_trips_for_all_permutations() {
    for index in 0..EXT_ORDER_COUNT {
        let order = ext_order_from_index(index);
        assert_eq!(ext_order_index(order), index);
    }
    assert_eq!(ext_order_from_index(-1), ExtKind::ALL);
    assert_eq!(
        ext_order_from_index(EXT_ORDER_COUNT + 9),
        ext_order_from_index(EXT_ORDER_COUNT - 1)
    );
}

#[test]
fn extended_effects_affect_audio_and_stay_finite() {
    let dry = render(Settings::default(), 220.0, 2000);
    let cases = [
        (
            "flanger",
            Settings {
                flanger_mix: 0.8,
                flanger_depth: 0.9,
                flanger_feedback: 0.6,
                ..Default::default()
            },
        ),
        (
            "bitcrusher",
            Settings {
                crusher_mix: 1.0,
                crusher_bits: 4.0,
                crusher_downsample: 4.0,
                ..Default::default()
            },
        ),
        (
            "stereo",
            Settings {
                stereo_mix: 1.0,
                stereo_width: 1.8,
                stereo_haas: 6.0,
                ..Default::default()
            },
        ),
        (
            "multiband",
            Settings {
                mbcomp_mix: 1.0,
                mbcomp_amount: 0.8,
                mbcomp_low: 4.0,
                mbcomp_high: 3.0,
                ..Default::default()
            },
        ),
        (
            "fx_filter",
            Settings {
                fx_filter_mix: 1.0,
                fx_filter_mode: 2,
                fx_filter_cutoff: 1200.0,
                ..Default::default()
            },
        ),
    ];
    for (label, settings) in cases {
        let wet = render(settings, 220.0, 2000);
        assert!(
            wet.iter().flatten().all(|x| x.is_finite()),
            "{label} produced non-finite output"
        );
        let diff: f32 = wet
            .iter()
            .zip(&dry)
            .map(|(a, b)| (a[0] - b[0]).abs() + (a[1] - b[1]).abs())
            .sum();
        assert!(diff > 0.5, "{label} had negligible audible effect: {diff}");
    }
}
