// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::sources::sample::{SampleVoice, SampleZoneSpec};

fn impulses(rate: f64, channels: u8) -> SampleZone {
    let frames = (rate * 0.5) as usize;
    let mut pcm = vec![0.0; frames * usize::from(channels)];
    for (seconds, amplitude) in [(0.0, 1.0), (0.1, 0.8), (0.25, 0.6), (0.4, 0.9)] {
        let frame = (seconds * rate) as usize;
        for channel in 0..usize::from(channels) {
            pcm[frame * usize::from(channels) + channel] =
                if channel == 0 { amplitude } else { -amplitude };
        }
    }
    SampleZone::new(
        SampleZoneSpec {
            sample_rate: rate,
            channels,
            key_low: 60,
            key_high: 72,
            root_key: 60,
            ..Default::default()
        },
        pcm,
    )
    .unwrap()
}

#[test]
fn transient_analysis_detects_attacks_at_multiple_rates_and_channel_counts() {
    for rate in [22_050.0, 44_100.0, 48_000.0, 96_000.0] {
        for channels in [1, 2] {
            let preview = analyze(&impulses(rate, channels), 0.5, 12).unwrap();
            assert_eq!(
                preview.markers.starts().len(),
                4,
                "{rate} Hz, {channels} channels"
            );
            for (&actual, time) in preview.markers.starts().iter().zip([0.0, 0.1, 0.25, 0.4]) {
                let expected = time * rate;
                assert!(
                    (actual as f64 - expected).abs() < rate * 0.007,
                    "{actual} != {expected}"
                );
                assert!(actual as f64 <= expected + 1.0, "attack was cut");
            }
            assert!(
                preview
                    .peaks
                    .iter()
                    .any(|[low, high]| *low < 0.0 || *high > 0.0)
            );
        }
    }
}

#[test]
fn silence_and_limits_are_respected() {
    let silence = SampleZone::new(SampleZoneSpec::default(), vec![0.0; 5000]).unwrap();
    assert_eq!(analyze(&silence, 1.0, 10).unwrap().markers.starts(), &[0]);
    assert!(analyze(&silence, 0.5, 0).is_err());
    let limited = analyze(&impulses(48_000.0, 2), 0.5, 2).unwrap();
    assert_eq!(limited.markers.starts().len(), 2);
    assert_eq!(limited.markers.limit(), 2);
    let single = SampleZone::new(SampleZoneSpec::default(), vec![0.0]).unwrap();
    assert!(analyze(&single, 0.5, 2).is_err());
}

#[test]
fn markers_remain_ordered_and_cannot_create_empty_slices() {
    let mut markers = SliceMarkers::new(100, 3).unwrap();
    assert_eq!(markers.insert(50), Some(1));
    assert_eq!(markers.insert(25), Some(1));
    assert_eq!(markers.insert(75), None);
    assert!(!markers.move_start(0, 20));
    assert!(markers.move_start(1, 99));
    assert_eq!(markers.starts(), &[0, 48, 50]);
    assert!(!markers.remove(0));
    assert!(markers.remove(1));
    assert_eq!(markers.range(1), Some(50..100));
    assert_eq!(markers.insert(50), None);
    assert_eq!(markers.insert(99), None);
}

#[test]
fn sliced_bank_preserves_pcm_mapping_and_plays_each_key_after_round_trip() {
    let source = SampleZone::new(
        SampleZoneSpec {
            key_low: 60,
            key_high: 63,
            root_key: 60,
            sample_rate: 48_000.0,
            channels: 2,
            loop_range: Some(2..8),
            ..Default::default()
        },
        (0..12)
            .flat_map(|i| [i as f32 / 16.0, -(i as f32) / 16.0])
            .collect(),
    )
    .unwrap();
    let other = SampleZone::new(
        SampleZoneSpec {
            key_low: 10,
            key_high: 10,
            root_key: 10,
            ..Default::default()
        },
        vec![0.25, 0.5],
    )
    .unwrap();
    let bank = SampleBank::new(vec![other, source.clone()]).unwrap();
    let mut markers = SliceMarkers::new(source.frame_count(), 4).unwrap();
    markers.insert(4).unwrap();
    markers.insert(8).unwrap();
    let sliced = slice_bank(&bank, 1, &markers).unwrap();
    let restored = SampleBank::decode(&sliced.encode().unwrap()).unwrap();
    assert_eq!(restored.zones().len(), 4);
    assert_eq!(restored.zones()[0].frame(0), [0.25; 2]);
    for index in 0..3 {
        let key = 60 + index as u8;
        let zone = restored.zone(key, 1.0).unwrap();
        assert_eq!(zone.frame_count(), 4);
        assert_eq!(zone.spec().root_key, key);
        let mut voice = SampleVoice::start(&restored, key, 1.0, 48_000.0).unwrap();
        for frame in 0..4 {
            let expected = source.frame(index * 4 + frame);
            assert_eq!(voice.next(&restored, 0.0, false), expected);
        }
    }
    assert_eq!(restored.zones()[1].spec().loop_range, Some(2..4));
    assert_eq!(restored.zones()[2].spec().loop_range, Some(0..4));
    assert_eq!(restored.zones()[3].spec().loop_range, None);
}

#[test]
fn slicing_rejects_out_of_range_mapping_and_mismatched_sources() {
    let zone = SampleZone::new(
        SampleZoneSpec {
            key_low: 60,
            key_high: 60,
            ..Default::default()
        },
        vec![0.25; 20],
    )
    .unwrap();
    let bank = SampleBank::new(vec![zone]).unwrap();
    let mut markers = SliceMarkers::new(20, 4).unwrap();
    markers.insert(10).unwrap();
    assert!(slice_bank(&bank, 0, &markers).is_err());
    assert!(slice_bank(&bank, 1, &markers).is_err());
    let other_length = SliceMarkers::new(21, 1).unwrap();
    assert!(slice_bank(&bank, 0, &other_length).is_err());
}
