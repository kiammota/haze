// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Decode and prepare imported wavetable periods outside the audio callback.

use std::path::Path;

use dsp::wavetable::{Wavetable, MAX_FRAMES};

use crate::table::{TableError, TableStore};

/// Maximum source period accepted by the shared wavetable resampler.
pub const MAX_FRAME_SIZE: usize = 65_536;

/// Decode off the audio thread and publish only if the destination is unchanged.
pub fn load_into(
    store: &TableStore,
    slot: usize,
    path: &Path,
    frame_size: usize,
    expected_revision: u64,
) -> Result<(), String> {
    let revision = store
        .slot_revision(slot)
        .ok_or(TableError::InvalidSlot)
        .map_err(|e| e.to_string())?;
    if revision != expected_revision {
        return Err(TableError::StaleRevision.to_string());
    }
    let table = load(path, frame_size)?;
    store
        .publish_slot_if_revision(slot, table, Some(expected_revision))
        .map_err(|e| e.to_string())
}

pub fn load(path: &Path, frame_size: usize) -> Result<Wavetable, String> {
    if !(2..=MAX_FRAME_SIZE).contains(&frame_size) {
        return Err("Invalid frame size".into());
    }
    let max = frame_size * MAX_FRAMES;
    // Reject out-of-range headers early. The decoder also enforces the limit
    // when the header is missing or inaccurate.
    if engine::sample::length_from_header(path)
        .is_some_and(|(frames, _)| frames < 2 || frames > max as u64)
    {
        return Err(format!(
            "Audio must contain 2 to {max} samples for this frame size"
        ));
    }
    let sample = engine::sample::load_bounded(path, max).map_err(|e| e.to_string())?;
    if sample.frames() < 2 || sample.frames() > max || sample.right.len() != sample.frames() {
        return Err("Invalid audio length".into());
    }
    let mut mono: Vec<f32> = sample
        .left
        .iter()
        .zip(&sample.right)
        .map(|(&l, &r)| l * 0.5 + r * 0.5)
        .collect();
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
            let samples: Vec<i16> = (0..512)
                .map(|i| ((std::f64::consts::TAU * i as f64 / 256.0).sin() * 16000.0) as i16)
                .collect();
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
        assert_eq!(table.frame(0).unwrap().len(), dsp::wavetable::TABLE_SIZE);
        assert!(table.frame(0).unwrap().iter().any(|v| v.abs() > 0.4));
        assert!(load(&fixture.0, 1).is_err());
        assert!(load(&fixture.0, MAX_FRAME_SIZE + 1).is_err());
        assert_eq!(load(&fixture.0, 128).unwrap().len(), 4);
    }

    #[test]
    fn import_targets_one_slot_and_rejects_stale_work() {
        let fixture = Fixture::new();
        let store = TableStore::default();
        let revision = store.slot_revision(2).unwrap();
        let untouched = store.snapshot_slot(0).unwrap().0;
        load_into(&store, 2, &fixture.0, 256, revision).unwrap();
        assert_eq!(store.snapshot_slot(2).unwrap().0.len(), 2);
        assert!(std::sync::Arc::ptr_eq(
            &untouched,
            &store.snapshot_slot(0).unwrap().0
        ));
        assert!(load_into(&store, 2, &fixture.0, 256, revision).is_err());
        assert!(load_into(&store, crate::table::TABLE_SLOTS, &fixture.0, 256, 0).is_err());
        let before = store.slot_revision(2).unwrap();
        assert!(load_into(&store, 2, &fixture.0, 1, before).is_err());
        assert_eq!(before, store.slot_revision(2).unwrap());
    }
}
