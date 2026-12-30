// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::source;
use crate::sample::{length_from_header, load, load_bounded, load_window, peaks};

struct TempWave(PathBuf);

impl TempWave {
    fn new(bytes: &[u8]) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("haze-wave-compat-{}-{id}.wav", std::process::id()));
        fs::write(&path, bytes).unwrap();
        Self(path)
    }
}

impl Drop for TempWave {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn chunk(name: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    let mut result = name.to_vec();
    result.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    result.extend_from_slice(bytes);
    if !bytes.len().is_multiple_of(2) {
        result.push(0);
    }
    result
}

fn wave(tag: u16, bits: u16, format_size: usize, extra: u8) -> Vec<u8> {
    let channels = 2u16;
    let rate = 44100u32;
    let align = channels * (bits / 8);
    let mut format = Vec::new();
    format.extend_from_slice(&tag.to_le_bytes());
    format.extend_from_slice(&channels.to_le_bytes());
    format.extend_from_slice(&rate.to_le_bytes());
    format.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    format.extend_from_slice(&align.to_le_bytes());
    format.extend_from_slice(&bits.to_le_bytes());
    format.resize(format_size, 0);
    if format_size > 18 {
        format[18] = extra;
    }
    let mut pcm = Vec::new();
    for i in 0..2400i32 {
        for value in [i * 2000 - 2_400_000, 2_400_000 - i * 2000] {
            match (tag, bits) {
                (1, 24) => pcm.extend_from_slice(&value.to_le_bytes()[..3]),
                (3, 32) => pcm.extend_from_slice(&(value as f32 / 8_388_608.0).to_le_bytes()),
                _ => unreachable!(),
            }
        }
    }
    // Check preservation of chunks before and after fmt and after the audio.
    let mut body = b"WAVE".to_vec();
    body.extend(chunk(b"JUNK", &[1, 2, 3]));
    body.extend(chunk(b"fmt ", &format));
    body.extend(chunk(b"data", &pcm));
    body.extend(chunk(b"LIST", b"INFO"));
    let mut result = b"RIFF".to_vec();
    result.extend_from_slice(&(body.len() as u32).to_le_bytes());
    result.extend(body);
    result
}

#[test]
fn empty_extended_pcm_headers_decode_like_canonical_files() {
    for (tag, bits) in [(1, 24), (3, 32)] {
        let canonical = TempWave::new(&wave(tag, bits, 16, 0));
        let expected = load(&canonical.0).unwrap();
        for size in [19, 20, 24, 32] {
            let original = wave(tag, bits, size, 0);
            let extended = TempWave::new(&original);
            assert_eq!(
                load(&extended.0).unwrap(),
                expected,
                "tag {tag}, fmt {size}"
            );
            assert_eq!(
                load_bounded(&extended.0, expected.frames()).unwrap(),
                expected
            );
            assert_eq!(
                length_from_header(&extended.0),
                Some((expected.frames() as u64, expected.rate))
            );
            assert_eq!(peaks(&extended.0).unwrap(), peaks(&canonical.0).unwrap());
            for start in [0, 37, 1023, expected.frames() - 3, expected.frames()] {
                let end = (start + 53).min(expected.frames());
                let window = load_window(&extended.0, start, 53).unwrap();
                assert_eq!(window.left, expected.left[start..end]);
                assert_eq!(window.right, expected.right[start..end]);
            }
            assert_eq!(
                fs::read(&extended.0).unwrap(),
                original,
                "source is unchanged"
            );
        }
    }
}

#[test]
fn view_seeks_across_the_header_and_preserves_non_audio_chunks() {
    let original = wave(1, 24, 20, 0);
    let file = TempWave::new(&original);
    let canonical = wave(1, 24, 16, 0);
    let mut view = source(File::open(&file.0).unwrap(), original.len() as u64).unwrap();
    assert_eq!(view.byte_len(), Some(canonical.len() as u64));
    for at in [0, 4, 12, 25, 36, 40, canonical.len() - 4] {
        view.seek(SeekFrom::Start(at as u64)).unwrap();
        let mut bytes = [0; 4];
        view.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, canonical[at..at + 4]);
    }
    assert!(view.seek(SeekFrom::Start(0)).is_ok());
    assert!(view.seek(SeekFrom::Current(-1)).is_err());
}

#[test]
fn nonempty_or_truncated_format_chunks_are_not_rewritten() {
    for bytes in [wave(1, 24, 20, 1), wave(1, 24, 16, 0), wave(1, 24, 18, 0)] {
        let file = TempWave::new(&bytes);
        let mut view = source(File::open(&file.0).unwrap(), bytes.len() as u64).unwrap();
        let mut actual = Vec::new();
        view.read_to_end(&mut actual).unwrap();
        assert_eq!(actual, bytes);
    }
    let mut truncated = wave(1, 24, 20, 0);
    truncated.truncate(32);
    let file = TempWave::new(&truncated);
    let mut view = source(File::open(&file.0).unwrap(), truncated.len() as u64).unwrap();
    let mut actual = Vec::new();
    view.read_to_end(&mut actual).unwrap();
    assert_eq!(actual, truncated);
}
