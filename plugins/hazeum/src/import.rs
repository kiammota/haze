// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Decode and prepare imported wavetable periods outside the audio callback.

use std::path::Path;

use dsp::wavetable::{Wavetable, MAX_FRAMES};

pub fn load(path: &Path, frame_size: usize) -> Result<Wavetable, String> {
    if !matches!(frame_size, 256 | 512 | 1024 | 2048 | 4096) {
        return Err("Invalid frame size".into());
    }
    let max = frame_size * MAX_FRAMES;
    // Refuse unbounded inputs before decoding. The decoded length is checked again below.
    let (frames, _) = engine::sample::length_from_header(path).ok_or("Cannot determine audio length")?;
    if frames < 2 || frames > max as u64 {
        return Err(format!("Audio must contain 2 to {max} samples for this frame size"));
    }
    let sample = engine::sample::load(path).map_err(|e| e.to_string())?;
    if sample.frames() < 2 || sample.frames() > max || sample.right.len() != sample.frames() {
        return Err("Invalid audio length".into());
    }
    let mut mono: Vec<f32> = sample.left.iter().zip(&sample.right).map(|(&l, &r)| (l + r) * 0.5).collect();
    mono.resize(mono.len().div_ceil(frame_size) * frame_size, 0.0);
    Wavetable::from_samples(&mono, frame_size).map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    pub struct Fixture(pub PathBuf);

    impl Fixture {
        pub fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "hazeum-import-{}-{}.wav",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let samples: Vec<i16> =
                (0..512).map(|i| ((std::f64::consts::TAU * i as f64 / 256.0).sin() * 16000.0) as i16).collect();
            let mut wav = Vec::new();
            wav.extend_from_slice(b"RIFF");
            wav.extend_from_slice(&(36u32 + samples.len() as u32 * 2).to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt ");
            wav.extend_from_slice(&16u32.to_le_bytes());
            wav.extend_from_slice(&1u16.to_le_bytes());
            wav.extend_from_slice(&1u16.to_le_bytes());
            wav.extend_from_slice(&48000u32.to_le_bytes());
            wav.extend_from_slice(&96000u32.to_le_bytes());
            wav.extend_from_slice(&2u16.to_le_bytes());
            wav.extend_from_slice(&16u16.to_le_bytes());
            wav.extend_from_slice(b"data");
            wav.extend_from_slice(&(samples.len() as u32 * 2).to_le_bytes());
            for sample in samples {
                wav.extend_from_slice(&sample.to_le_bytes());
            }
            std::fs::write(&path, wav).unwrap();
            Self(path)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn wav_import_splits_periods_and_validates_frame_size() {
        let fixture = Fixture::new();
        let table = load(&fixture.0, 256).unwrap();
        assert_eq!(table.len(), 2);
        assert_eq!(table.frame(0).unwrap().len(), 1024);
        assert!(table.frame(0).unwrap().iter().any(|v| v.abs() > 0.4));
        assert!(load(&fixture.0, 123).is_err());
    }
}
