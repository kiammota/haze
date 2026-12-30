// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use hazeum::effects::{
    ext_order_from_index, ext_order_index, order_from_index, order_index, Effects, ExtKind, Kind,
    Settings, EXT_ORDER_COUNT, ORDER_COUNT,
};

fn input(frame: usize) -> [f32; 2] {
    let t = frame as f64 / 48000.0;
    let x = (std::f64::consts::TAU * 223.0 * t).sin() * 0.35
        + (std::f64::consts::TAU * 1379.0 * t).sin() * 0.12;
    [x as f32, (x * 0.7) as f32]
}

fn render(settings: Settings) -> Vec<[f32; 2]> {
    let mut effects = Effects::new(48000.0, settings);
    (0..16000).map(|i| effects.process(input(i))).collect()
}

#[test]
fn each_effect_changes_the_signal_and_bypass_is_exact() {
    let dry = render(Settings::default());
    for (frame, sample) in dry.iter().enumerate() {
        assert_eq!(*sample, input(frame));
    }
    let settings = [
        Settings {
            distortion_mix: 1.0,
            distortion_drive: 8.0,
            ..Default::default()
        },
        Settings {
            chorus_mix: 0.8,
            chorus_depth: 1.0,
            ..Default::default()
        },
        Settings {
            phaser_mix: 0.8,
            phaser_depth: 1.0,
            ..Default::default()
        },
        Settings {
            delay_mix: 0.8,
            delay_time: 0.015,
            delay_feedback: 0.5,
            ..Default::default()
        },
        Settings {
            reverb_mix: 0.8,
            reverb_size: 0.8,
            ..Default::default()
        },
        Settings {
            eq_mix: 1.0,
            eq_low: 8.0,
            eq_mid: -4.0,
            eq_high: 5.0,
            ..Default::default()
        },
        Settings {
            compressor_mix: 1.0,
            compressor_threshold: -30.0,
            compressor_ratio: 8.0,
            compressor_attack: 0.001,
            ..Default::default()
        },
    ];
    for (kind, settings) in Kind::ALL.into_iter().zip(settings) {
        let wet = render(settings);
        assert!(wet.iter().flatten().all(|x| x.is_finite()), "{kind:?}");
        let difference: f64 = wet
            .iter()
            .zip(&dry)
            .flat_map(|(a, b)| a.iter().zip(b).map(|(a, b)| f64::from(*a - *b).powi(2)))
            .sum();
        assert!(
            difference > 0.01,
            "{kind:?} does not affect audio: {difference}"
        );
    }
}

#[test]
fn each_extended_effect_changes_signal_and_order_is_bijective() {
    for index in 0..EXT_ORDER_COUNT {
        assert_eq!(ext_order_index(ext_order_from_index(index)), index);
    }
    let dry = render(Settings::default());
    let cases = [
        (
            ExtKind::Flanger,
            Settings {
                flanger_mix: 0.8,
                flanger_depth: 0.9,
                ..Default::default()
            },
        ),
        (
            ExtKind::Bitcrusher,
            Settings {
                crusher_mix: 1.0,
                crusher_bits: 5.0,
                crusher_downsample: 6.0,
                ..Default::default()
            },
        ),
        (
            ExtKind::StereoEnhancer,
            Settings {
                stereo_mix: 1.0,
                stereo_width: 1.8,
                stereo_haas: 0.008,
                ..Default::default()
            },
        ),
        (
            ExtKind::MultibandCompressor,
            Settings {
                mbcomp_mix: 1.0,
                mbcomp_amount: 0.85,
                ..Default::default()
            },
        ),
        (
            ExtKind::FxFilter,
            Settings {
                fx_filter_mix: 1.0,
                fx_filter_mode: 1,
                fx_filter_cutoff: 380.0,
                ..Default::default()
            },
        ),
    ];
    for (kind, settings) in cases {
        let wet = render(settings);
        assert!(wet.iter().flatten().all(|x| x.is_finite()), "{kind:?}");
        let difference: f64 = wet
            .iter()
            .zip(&dry)
            .flat_map(|(a, b)| a.iter().zip(b).map(|(a, b)| f64::from(*a - *b).powi(2)))
            .sum();
        assert!(
            difference > 0.01,
            "{kind:?} does not affect audio: {difference}"
        );
    }
    let pre = render(Settings {
        ext_pre: true,
        crusher_mix: 0.9,
        crusher_bits: 6.0,
        distortion_mix: 1.0,
        distortion_drive: 10.0,
        ..Default::default()
    });
    let post = render(Settings {
        ext_pre: false,
        crusher_mix: 0.9,
        crusher_bits: 6.0,
        distortion_mix: 1.0,
        distortion_drive: 10.0,
        ..Default::default()
    });
    let route_diff: f64 = pre
        .iter()
        .zip(&post)
        .flat_map(|(a, b)| a.iter().zip(b).map(|(a, b)| f64::from(*a - *b).powi(2)))
        .sum();
    assert!(
        route_diff > 0.01,
        "Pre vs Post extended FX routing should be audible"
    );
}

#[test]
fn effect_order_is_reproducible_and_audible() {
    for index in 0..ORDER_COUNT {
        assert_eq!(order_index(order_from_index(index)), index);
    }
    let mut reversed = Kind::ALL;
    reversed.reverse();
    let common = Settings {
        distortion_mix: 1.0,
        distortion_drive: 8.0,
        eq_mix: 1.0,
        eq_low: 10.0,
        eq_high: -6.0,
        ..Default::default()
    };
    let a = render(common);
    let b = render(Settings {
        order: order_index(reversed) as u16,
        ..common
    });
    let difference: f64 = a
        .iter()
        .zip(&b)
        .flat_map(|(a, b)| a.iter().zip(b).map(|(a, b)| f64::from(*a - *b).powi(2)))
        .sum();
    assert!(difference > 0.01, "reordering is inaudible: {difference}");
}

#[test]
fn delay_and_reverb_have_tails_and_reset_clears_them() {
    for settings in [
        Settings {
            delay_mix: 1.0,
            delay_time: 0.01,
            delay_feedback: 0.7,
            ..Default::default()
        },
        Settings {
            reverb_mix: 1.0,
            reverb_size: 0.8,
            ..Default::default()
        },
    ] {
        let mut effects = Effects::new(48000.0, settings);
        effects.process([1.0, -0.5]);
        let tail: f64 = (0..8000)
            .map(|_| {
                let [l, r] = effects.process([0.0; 2]);
                f64::from(l).powi(2) + f64::from(r).powi(2)
            })
            .sum();
        assert!(tail > 1e-6, "missing tail: {tail}");
        effects.reset(settings);
        assert!((0..8000).all(|_| effects.process([0.0; 2]) == [0.0; 2]));
    }
}
