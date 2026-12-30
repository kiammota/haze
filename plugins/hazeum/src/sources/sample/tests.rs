// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn zone(spec: SampleZoneSpec, pcm: &[f32]) -> SampleZone {
    SampleZone::new(spec, pcm.to_vec()).expect("valid test zone")
}

fn root_spec() -> SampleZoneSpec {
    SampleZoneSpec {
        sample_rate: 48_000.0,
        ..SampleZoneSpec::default()
    }
}

fn bank(zones: Vec<SampleZone>) -> SampleBank {
    SampleBank::new(zones).expect("valid test bank")
}

fn close(a: [f32; 2], b: [f32; 2]) {
    for (actual, expected) in a.into_iter().zip(b) {
        assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
    }
}

#[test]
fn stereo_and_mono_frames_are_interpolated_without_crossing_channels() {
    let stereo = zone(
        SampleZoneSpec {
            channels: 2,
            ..root_spec()
        },
        &[0.0, 1.0, 1.0, -1.0],
    );
    close(stereo.frame(0), [0.0, 1.0]);
    close(stereo.interpolated_frame(0.5, false), [0.5, 0.0]);
    close(stereo.frame(2), [0.0, 0.0]);
    close(stereo.frame(usize::MAX), [0.0, 0.0]);
    let mono = zone(root_spec(), &[0.5, -0.5]);
    close(mono.interpolated_frame(0.5, false), [0.0, 0.0]);
    close(mono.frame(0), [0.5, 0.5]);
}

#[test]
fn mapping_uses_key_velocity_and_first_matching_zone() {
    let low = zone(
        SampleZoneSpec {
            key_high: 59,
            velocity_high: 0.5,
            ..root_spec()
        },
        &[0.25, 0.5],
    );
    let high = zone(
        SampleZoneSpec {
            key_low: 60,
            velocity_low: 0.5,
            ..root_spec()
        },
        &[1.0, 0.0],
    );
    let fallback = zone(root_spec(), &[-1.0, 0.0]);
    let bank = bank(vec![low, high, fallback]);
    assert_eq!(bank.zone_index(59, 0.5), Some(0));
    assert_eq!(bank.zone_index(60, 0.5), Some(1));
    assert_eq!(bank.zone_index(60, 0.25), Some(2));
    assert_eq!(bank.zone_index(128, 0.5), None);
    assert_eq!(bank.zone_index(60, f32::NAN), None);
    let mut first = SampleVoice::start_first(&bank, 60, 0.8, 48_000.0).unwrap();
    close(first.next(&bank, 0.0, false), [0.25; 2]);
    let mut mapped = SampleVoice::start(&bank, 60, 0.8, 48_000.0).unwrap();
    close(mapped.next(&bank, 0.0, false), [1.0; 2]);
}

#[test]
fn pitch_and_sample_rate_control_the_read_position() {
    let sample = zone(root_spec(), &[0.0, 0.25, 0.5, 0.75, 1.0]);
    let bank = bank(vec![sample]);
    let mut half_rate = SampleVoice::start(&bank, 60, 1.0, 96_000.0).unwrap();
    close(half_rate.next(&bank, 0.0, false), [0.0; 2]);
    close(half_rate.next(&bank, 0.0, false), [0.125; 2]);
    let mut octave = SampleVoice::start(&bank, 72, 1.0, 48_000.0).unwrap();
    close(octave.next(&bank, 0.0, false), [0.0; 2]);
    close(octave.next(&bank, 0.0, false), [0.5; 2]);
    let mut transposed = SampleVoice::start(&bank, 60, 1.0, 48_000.0).unwrap();
    close(transposed.next_ratio(&bank, 2.0, false), [0.0; 2]);
    close(transposed.next(&bank, 0.0, false), [0.5; 2]);
    close(transposed.next(&bank, 0.0, false), [0.75; 2]);
    close(transposed.next(&bank, 0.0, false), [1.0; 2]);
    close(transposed.next(&bank, 0.0, false), [0.0; 2]);
    assert!(!transposed.active());
}

#[test]
fn changing_output_rate_preserves_position_and_initial_offset() {
    let bank = bank(vec![zone(root_spec(), &[0.0, 0.25, 0.5, 0.75, 1.0])]);
    let mut voice = SampleVoice::start(&bank, 60, 1.0, 48_000.0).unwrap();
    voice.set_position(&bank, 0.5);
    close(voice.next(&bank, 0.0, false), [0.5; 2]);
    assert!(voice.set_output_rate(96_000.0));
    close(voice.next(&bank, 0.0, false), [0.75; 2]);
    close(voice.next(&bank, 0.0, false), [0.875; 2]);
    assert!(!voice.set_output_rate(f64::INFINITY));
}

#[test]
fn loop_interpolation_wraps_to_the_loop_start_and_preserves_preroll() {
    let sample = zone(
        SampleZoneSpec {
            loop_range: Some(1..4),
            ..root_spec()
        },
        &[0.0, 0.25, 0.5, 0.75, 1.0],
    );
    close(sample.interpolated_frame(0.5, true), [0.125; 2]);
    close(sample.interpolated_frame(3.5, true), [0.5; 2]);
    close(sample.interpolated_frame(4.5, true), [0.375; 2]);
    close(sample.interpolated_frame(3.5, false), [0.875; 2]);
    let bank = bank(vec![sample]);
    let mut voice = SampleVoice::start(&bank, 60, 1.0, 48_000.0).unwrap();
    let actual: Vec<_> = (0..8).map(|_| voice.next(&bank, 0.0, true)[0]).collect();
    assert_eq!(actual, [0.0, 0.25, 0.5, 0.75, 0.25, 0.5, 0.75, 0.25]);
}

#[test]
fn invalid_data_and_out_of_range_reads_are_safe() {
    assert!(matches!(
        SampleZone::new(
            SampleZoneSpec {
                channels: 0,
                ..root_spec()
            },
            vec![0.0]
        ),
        Err(SampleError::InvalidZone)
    ));
    assert!(matches!(
        SampleZone::new(
            SampleZoneSpec {
                loop_range: Some(1..3),
                ..root_spec()
            },
            vec![0.0; 2]
        ),
        Err(SampleError::InvalidZone)
    ));
    assert!(matches!(
        SampleZone::new(root_spec(), vec![f32::NAN]),
        Err(SampleError::InvalidPcm)
    ));
    assert!(matches!(
        SampleZone::new(root_spec(), vec![17.0]),
        Err(SampleError::InvalidPcm)
    ));
    let sample = zone(root_spec(), &[0.25, 0.5]);
    close(sample.interpolated_frame(f64::NAN, true), [0.0; 2]);
    close(sample.interpolated_frame(-1.0, true), [0.0; 2]);
    let bank = bank(vec![sample]);
    assert!(SampleVoice::start(&bank, 60, 1.0, f64::NAN).is_none());
    assert!(SampleVoice::start_zone(&bank, 1, 60, 48_000.0).is_none());
    let mut voice = SampleVoice::start(&bank, 60, 1.0, 48_000.0).unwrap();
    close(voice.next(&SampleBank::default(), 0.0, false), [0.0; 2]);
    assert!(!voice.active());
}

#[test]
fn bank_codec_roundtrips_mapping_loops_and_pcm() {
    let spec = SampleZoneSpec {
        key_low: 30,
        key_high: 80,
        velocity_low: 0.25,
        velocity_high: 0.75,
        root_key: 48,
        channels: 2,
        loop_range: Some(1..3),
        ..root_spec()
    };
    let original = bank(vec![zone(spec.clone(), &[0.1, -0.2, 0.3, -0.4, 0.5, -0.6])]);
    let bytes = original.encode().unwrap();
    let decoded = SampleBank::decode(&bytes).unwrap();
    assert_eq!(decoded.zones()[0].spec(), &spec);
    for i in 0..3 {
        close(decoded.zones()[0].frame(i), original.zones()[0].frame(i));
    }
    assert_eq!(decoded.encode().unwrap(), bytes);
    assert!(SampleBank::decode(&bytes[..bytes.len() - 1]).is_err());
    let mut corrupt = bytes.clone();
    corrupt.push(0);
    assert!(SampleBank::decode(&corrupt).is_err());
    corrupt = bytes;
    corrupt[4] = 2;
    assert!(matches!(
        SampleBank::decode(&corrupt),
        Err(SampleError::UnsupportedFormat)
    ));
}

fn wav(
    encoding: u16,
    channels: u16,
    bits: u16,
    pcm: &[u8],
    extra: Option<(&[u8; 4], &[u8])>,
) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(name);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
    }
    let mut fmt = Vec::new();
    let block = channels * (bits / 8);
    fmt.extend_from_slice(&encoding.to_le_bytes());
    fmt.extend_from_slice(&channels.to_le_bytes());
    fmt.extend_from_slice(&48_000_u32.to_le_bytes());
    fmt.extend_from_slice(&(48_000 * u32::from(block)).to_le_bytes());
    fmt.extend_from_slice(&block.to_le_bytes());
    fmt.extend_from_slice(&bits.to_le_bytes());
    let mut out = b"RIFF\0\0\0\0WAVE".to_vec();
    chunk(&mut out, b"fmt ", &fmt);
    if let Some((name, data)) = extra {
        chunk(&mut out, name, data);
    }
    chunk(&mut out, b"data", pcm);
    let size = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    out
}

#[test]
fn wav_import_supports_pcm_and_float_and_rejects_truncation() {
    let cases = [
        (1, 8, vec![0, 128], [-1.0, 0.0]),
        (1, 16, vec![0, 128, 0, 0], [-1.0, 0.0]),
        (1, 24, vec![0, 0, 128, 0, 0, 0], [-1.0, 0.0]),
        (1, 32, vec![0, 0, 0, 128, 0, 0, 0, 0], [-1.0, 0.0]),
        (
            3,
            32,
            [0.25_f32.to_le_bytes(), (-0.5_f32).to_le_bytes()].concat(),
            [0.25, -0.5],
        ),
    ];
    for (encoding, bits, pcm, expected) in cases {
        let bytes = wav(encoding, 2, bits, &pcm, None);
        let sample = SampleZone::from_wav(&bytes, root_spec()).unwrap();
        close(sample.frame(0), expected);
        assert_eq!(sample.sample_rate(), 48_000.0);
        assert_eq!(sample.spec().channels, 2);
        assert!(SampleZone::from_wav(&bytes[..bytes.len() - 1], root_spec()).is_err());
    }
}

#[test]
fn wav_sampler_loop_uses_inclusive_end_from_the_file() {
    let mut smpl = vec![0_u8; 60];
    smpl[28..32].copy_from_slice(&1_u32.to_le_bytes());
    smpl[44..48].copy_from_slice(&1_u32.to_le_bytes());
    smpl[48..52].copy_from_slice(&3_u32.to_le_bytes());
    let bytes = wav(1, 1, 8, &[128, 144, 160, 176, 192], Some((b"smpl", &smpl)));
    let sample = SampleZone::from_wav(&bytes, root_spec()).unwrap();
    assert_eq!(sample.spec().loop_range, Some(1..4));
    close(sample.interpolated_frame(3.5, true), [0.25; 2]);
}

#[test]
fn wav_extensible_accepts_standard_pcm_subtype_only() {
    let mut bytes = wav(1, 2, 16, &[0, 128, 0, 64], None);
    let extension = [
        22, 0, 16, 0, 3, 0, 0, 0, // Extension size, valid bits, channel mask.
        1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
    ];
    bytes.splice(36..36, extension);
    bytes[16..20].copy_from_slice(&40_u32.to_le_bytes());
    bytes[20..22].copy_from_slice(&0xfffe_u16.to_le_bytes());
    let length = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&length.to_le_bytes());
    let sample = SampleZone::from_wav(&bytes, root_spec()).unwrap();
    close(sample.frame(0), [-1.0, 0.5]);
    bytes[44] = 0;
    assert!(matches!(
        SampleZone::from_wav(&bytes, root_spec()),
        Err(SampleError::UnsupportedFormat)
    ));
}
