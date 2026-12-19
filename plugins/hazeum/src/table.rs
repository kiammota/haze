// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Wavetable ownership and publication. Building and destroying tables happens off the audio thread.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crossbeam_queue::ArrayQueue;
use dsp::wavetable::{Error, Wavetable};
use nih_plug::params::persist::PersistentField;

/// A bounded handoff from the editor or state loader to the audio callback.
/// The callback returns old tables to the producer for destruction.
pub struct TableStore {
    published: Mutex<Arc<Wavetable>>,
    pending: ArrayQueue<Arc<Wavetable>>,
    retired: ArrayQueue<Arc<Wavetable>>,
    revision: AtomicU64,
}

fn factory_table() -> Arc<Wavetable> {
    static FACTORY: OnceLock<Arc<Wavetable>> = OnceLock::new();
    FACTORY.get_or_init(|| Arc::new(crate::synth::factory_table())).clone()
}

impl Default for TableStore {
    fn default() -> Self {
        let table = factory_table();
        Self {
            published: Mutex::new(table),
            pending: ArrayQueue::new(1),
            retired: ArrayQueue::new(4),
            revision: AtomicU64::new(0),
        }
    }
}

impl TableStore {
    /// Restore the original bank after importing or editing a wavetable.
    pub fn restore_factory(&self) {
        self.publish(factory_table().as_ref().clone());
    }

    fn collect(&self) {
        while let Some(old) = self.retired.pop() {
            drop(old);
        }
    }

    /// Current editor view. Call only outside the audio callback.
    pub fn snapshot(&self) -> Arc<Wavetable> {
        self.collect();
        self.published.lock().expect("wavetable lock poisoned").clone()
    }

    /// Publish an already built table. Intermediate updates may be coalesced.
    pub fn publish(&self, table: Wavetable) {
        self.publish_if_revision(table, None);
    }

    /// Publish only if no newer edit superseded an asynchronous import.
    pub fn publish_if_revision(&self, table: Wavetable, expected: Option<u64>) -> bool {
        self.collect();
        let mut published = self.published.lock().expect("wavetable lock poisoned");
        if expected.is_some_and(|v| v != self.revision()) {
            return false;
        }
        let table = Arc::new(table);
        *published = table.clone();
        drop(self.pending.force_push(table));
        self.revision.fetch_add(1, Ordering::Release);
        true
    }

    /// Build only the changed frame. All FFTs and allocations happen on the caller's thread.
    pub fn edit_frame(&self, index: usize, samples: &[f32]) -> Result<(), Error> {
        let mut table = self.snapshot().as_ref().clone();
        table.replace_frame(index, samples)?;
        self.publish(table);
        Ok(())
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Audio-thread only. The fallback retains ownership if the retirement queue is unexpectedly full.
    /// No locks, allocations, or table destruction occur here.
    pub fn take(&self, current: &mut Arc<Wavetable>, fallback: &mut Option<Arc<Wavetable>>) {
        if let Some(old) = fallback.take() {
            if let Err(old) = self.retired.push(old) {
                *fallback = Some(old);
                return;
            }
        }
        if self.retired.is_full() {
            return;
        }
        if let Some(next) = self.pending.pop() {
            let old = std::mem::replace(current, next);
            if let Err(old) = self.retired.push(old) {
                *fallback = Some(old);
            }
        }
    }
}

impl<'a> PersistentField<'a, Vec<Vec<f32>>> for TableStore {
    fn set(&self, frames: Vec<Vec<f32>>) {
        let frames: Vec<_> = frames.iter().map(Vec::as_slice).collect();
        if let Ok(table) = Wavetable::from_frames(&frames) {
            self.publish(table);
        }
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Vec<Vec<f32>>) -> R,
    {
        let table = self.snapshot();
        let frames = (0..table.len()).map(|i| table.frame(i).unwrap().to_vec()).collect();
        f(&frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_publish_without_mutating_the_audio_snapshot() {
        let store = TableStore::default();
        let mut audio = store.snapshot();
        let original = audio.clone();
        let silence = vec![0.0; 1024];
        store.edit_frame(0, &silence).unwrap();
        assert!(audio.frame(0).unwrap().iter().any(|x| x.abs() > 0.5));
        let mut retired = None;
        store.take(&mut audio, &mut retired);
        assert!(audio.frame(0).unwrap().iter().all(|x| *x == 0.0));
        assert!(original.frame(0).unwrap().iter().any(|x| x.abs() > 0.5));
        assert!(retired.is_none());
    }

    #[test]
    fn edited_table_changes_the_running_voice_at_the_next_block() {
        use crate::synth::{Note, Synth};
        let params = crate::params::WaveParams::default();
        let mut audio = params.table.snapshot();
        let mut synth = Synth::default();
        let settings = params.settings();
        synth.note_on(Note { channel: 0, key: 69, id: None }, 1.0, settings, |_| {});
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        synth.render(&audio, settings, 48000.0, &mut l, &mut r, |_| {});
        assert!(l.iter().any(|v| v.abs() > 0.05));
        params.table.edit_frame(0, &[0.0; 1024]).unwrap();
        params.table.take(&mut audio, &mut None);
        l.fill(0.0);
        r.fill(0.0);
        synth.render(&audio, settings, 48000.0, &mut l, &mut r, |_| {});
        assert!(l.iter().chain(&r).all(|v| *v == 0.0));
    }

    #[test]
    fn persistence_restores_frames_and_rejects_invalid_state() {
        let store = TableStore::default();
        let saved = store.map(Clone::clone);
        let restored = TableStore::default();
        restored.set(saved.clone());
        let revision = restored.revision();
        restored.set(vec![vec![f32::NAN; 8]]);
        assert_eq!(revision, restored.revision());
        let table = restored.snapshot();
        assert_eq!(table.len(), saved.len());
        assert_eq!(table.frame(2).unwrap(), saved[2]);
    }

    #[test]
    fn plugin_state_roundtrip_restores_the_audio_table() {
        use nih_plug::prelude::Params;
        let params = crate::params::WaveParams::default();
        params.table.edit_frame(0, &[0.0; 1024]).unwrap();
        let state = params.serialize_fields();
        let restored = crate::params::WaveParams::default();
        let mut audio = restored.table.snapshot();
        restored.deserialize_fields(&state);
        restored.table.take(&mut audio, &mut None);
        assert!(audio.frame(0).unwrap().iter().all(|v| *v == 0.0));
    }

    #[test]
    fn late_import_cannot_overwrite_a_newer_edit() {
        let store = TableStore::default();
        let old = store.revision();
        store.edit_frame(0, &[0.0; 1024]).unwrap();
        assert!(!store.publish_if_revision(crate::synth::factory_table(), Some(old)));
        assert!(store.snapshot().frame(0).unwrap().iter().all(|v| *v == 0.0));
    }

    #[test]
    fn rapid_edits_coalesce_and_keep_the_latest_table() {
        let store = TableStore::default();
        let mut audio = store.snapshot();
        let mut retired = None;
        for value in 1..=24 {
            store.edit_frame(0, &[value as f32 / 24.0; 16]).unwrap();
        }
        store.take(&mut audio, &mut retired);
        assert_eq!(audio.frame(0).unwrap(), &[1.0; 1024]);
    }
}
