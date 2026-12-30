// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::sources::sample::{SampleZone, SampleZoneSpec};

fn bank(stereo: bool) -> SampleBank {
    let channels = if stereo { 2 } else { 1 };
    let spec = SampleZoneSpec {
        channels,
        sample_rate: 1_000.0,
        loop_range: Some(10..90),
        ..Default::default()
    };
    let pcm = (0..100)
        .flat_map(|i| {
            let value = (i as f32 * 0.13).sin();
            if stereo {
                vec![value, -value]
            } else {
                vec![value]
            }
        })
        .collect();
    SampleBank::new(vec![SampleZone::new(spec, pcm).unwrap()]).unwrap()
}

#[test]
fn grains_are_audible_and_repeatably_scheduled() {
    let bank = bank(false);
    let settings = GranularSettings {
        position: 0.4,
        size_seconds: 0.05,
        density_hz: 40.0,
        looping: true,
        ..Default::default()
    };
    let mut first = GranularVoice::start(&bank, 60, 0.8, 1_000.0).unwrap();
    let mut second = first;
    let samples: Vec<_> = (0..300)
        .map(|_| {
            let a = first.next_ratio(&bank, 1.0, settings);
            let b = second.next_ratio(&bank, 1.0, settings);
            assert_eq!(a, b);
            assert_eq!(a[0], a[1]);
            a[0]
        })
        .collect();
    assert!(samples.iter().any(|v| v.abs() > 0.1));
}

#[test]
fn scan_speed_pitch_and_spread_change_the_signal() {
    let bank = bank(true);
    let settings = GranularSettings {
        position: 0.5,
        size_seconds: 0.05,
        density_hz: 50.0,
        looping: true,
        ..Default::default()
    };
    let mut normal = GranularVoice::start(&bank, 60, 1.0, 1_000.0).unwrap();
    let mut pitched = normal;
    let mut spread = normal;
    let mut frozen = normal;
    let mut differences = [0; 3];
    for _ in 0..200 {
        let a = normal.next_ratio(&bank, 1.0, settings);
        let b = pitched.next_ratio(&bank, 2.0, settings);
        let c = spread.next_ratio(
            &bank,
            1.0,
            GranularSettings {
                spread: 1.0,
                ..settings
            },
        );
        let d = frozen.next_ratio(
            &bank,
            1.0,
            GranularSettings {
                speed: 0.0,
                ..settings
            },
        );
        differences[0] += usize::from((a[0] - b[0]).abs() > 0.01);
        differences[1] += usize::from((a[0] - c[0]).abs() > 0.01);
        differences[2] += usize::from((a[0] - d[0]).abs() > 0.01);
    }
    assert!(differences.iter().all(|&count| count > 0));
}

#[test]
fn bounded_pool_and_invalid_inputs_do_not_produce_nonfinite_audio() {
    let bank = bank(false);
    assert!(GranularVoice::start(&bank, 60, f32::NAN, 48_000.0).is_none());
    assert!(GranularVoice::start(&bank, 60, 1.0, 0.0).is_none());
    let mut voice = GranularVoice::start(&bank, 60, 1.0, 1_000.0).unwrap();
    let settings = GranularSettings {
        position: f32::NAN,
        size_seconds: f32::INFINITY,
        density_hz: 1000.0,
        jitter: f32::NAN,
        spread: f32::INFINITY,
        speed: f32::NAN,
        looping: true,
    };
    for _ in 0..1000 {
        assert!(
            voice
                .next_ratio(&bank, f64::NAN, settings)
                .iter()
                .all(|v| v.is_finite())
        );
    }
    assert!(
        voice
            .grains
            .iter()
            .filter(|grain| grain.remaining > 0)
            .count()
            <= MAX_GRAINS
    );
}

#[test]
fn semitone_and_ratio_paths_agree_after_switching() {
    let bank = bank(false);
    let settings = GranularSettings {
        position: 0.4,
        looping: true,
        ..Default::default()
    };
    let mut semitone = GranularVoice::start(&bank, 60, 1.0, 1_000.0).unwrap();
    let mut ratio = semitone;
    for _ in 0..30 {
        semitone.next(&bank, 12.0, settings);
        ratio.next_ratio(&bank, 2.0, settings);
    }
    for _ in 0..50 {
        assert_eq!(
            semitone.next(&bank, 0.0, settings),
            ratio.next(&bank, 0.0, settings)
        );
    }
}

#[test]
fn changing_output_rate_preserves_grain_and_scheduler_time() {
    let bank = bank(false);
    let settings = GranularSettings {
        position: 0.4,
        looping: true,
        ..Default::default()
    };
    let mut voice = GranularVoice::start(&bank, 60, 1.0, 1_000.0).unwrap();
    for _ in 0..10 {
        voice.next_ratio(&bank, 1.0, settings);
    }
    let remaining = voice.grains[0].remaining;
    let until_spawn = voice.until_spawn;
    let position = voice.grains[0].position;
    voice.set_output_rate(2_000.0);
    assert_eq!(voice.grains[0].remaining, remaining * 2);
    assert_eq!(voice.until_spawn, until_spawn * 2.0);
    assert_eq!(voice.grains[0].position, position);
    voice.set_output_rate(f64::NAN);
    assert_eq!(voice.output_rate, 2_000.0);
}
