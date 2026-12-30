// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Immutable wavetable slots and bounded publication to the audio callback.
//! Construction, persistence, and destruction of tables happen outside the callback.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crossbeam_queue::ArrayQueue;
use dsp::wavetable::{Error as DspError, Wavetable};
use nih_plug::params::persist::PersistentField;
use crate::sources::spectral::Spectrum;

/// Slot zero is the original, separately persisted wavetable.
pub const TABLE_SLOTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableError {
    InvalidSlot,
    StaleRevision,
    InvalidBank,
    Dsp(DspError),
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSlot => f.write_str("Invalid wavetable slot"),
            Self::StaleRevision => f.write_str("The wavetable changed during the operation"),
            Self::InvalidBank => f.write_str("Invalid wavetable bank"),
            Self::Dsp(error) => std::fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for TableError {}

impl From<DspError> for TableError {
    fn from(error: DspError) -> Self {
        Self::Dsp(error)
    }
}

/// An immutable set of independently replaceable, band-limited tables.
#[derive(Clone)]
pub struct TableSnapshot {
    slots: [Arc<Wavetable>; TABLE_SLOTS],
    spectra: [Arc<Spectrum>; TABLE_SLOTS],
    slot_revisions: [u64; TABLE_SLOTS],
    revision: u64,
}

impl TableSnapshot {
    pub fn table(&self, slot: usize) -> Option<&Wavetable> {
        self.slots.get(slot).map(Arc::as_ref)
    }

    /// Borrow all tables for a render segment without cloning any reference counts.
    pub fn refs(&self) -> [&Wavetable; TABLE_SLOTS] {
        std::array::from_fn(|slot| self.slots[slot].as_ref())
    }

    /// Spectral analysis is prepared together with the corresponding table.
    pub fn spectra(&self) -> [&Spectrum; TABLE_SLOTS] {
        std::array::from_fn(|slot| self.spectra[slot].as_ref())
    }
}

struct Core {
    published: Mutex<Arc<TableSnapshot>>,
    pending: ArrayQueue<Arc<TableSnapshot>>,
    retired: ArrayQueue<Arc<TableSnapshot>>,
    revision: AtomicU64,
}

/// The original persisted table and the owner of the shared table library.
pub struct TableStore {
    core: Arc<Core>,
}

/// The persisted view of slots 1–3. Shares the same publication path as slot zero.
pub struct ExtraTables {
    core: Arc<Core>,
}

fn factory_tables() -> &'static [Arc<Wavetable>; TABLE_SLOTS] {
    use crate::presets::TableShape;
    static FACTORY: OnceLock<[Arc<Wavetable>; TABLE_SLOTS]> = OnceLock::new();
    FACTORY.get_or_init(|| {
        [
            TableShape::Legacy,
            TableShape::Round,
            TableShape::Reed,
            TableShape::Glass,
        ]
        .map(|shape| Arc::new(shape.build()))
    })
}

fn factory_spectra() -> &'static [Arc<Spectrum>; TABLE_SLOTS] {
    static FACTORY: OnceLock<[Arc<Spectrum>; TABLE_SLOTS]> = OnceLock::new();
    FACTORY.get_or_init(|| {
        std::array::from_fn(|slot| Arc::new(Spectrum::from_table(factory_tables()[slot].as_ref())))
    })
}

impl Default for TableStore {
    fn default() -> Self {
        let initial = Arc::new(TableSnapshot {
            slots: factory_tables().clone(),
            spectra: factory_spectra().clone(),
            slot_revisions: [0; TABLE_SLOTS],
            revision: 0,
        });
        Self {
            core: Arc::new(Core {
                published: Mutex::new(initial),
                pending: ArrayQueue::new(1),
                retired: ArrayQueue::new(4),
                revision: AtomicU64::new(0),
            }),
        }
    }
}

impl Core {
    /// Only producers and readers outside the audio callback may collect retired snapshots.
    fn collect(&self) {
        while let Some(old) = self.retired.pop() {
            drop(old);
        }
    }

    /// Compare revisions while holding the publication lock, then publish a single snapshot.
    fn update(
        &self,
        expected_global: Option<u64>,
        expected_slot: Option<(usize, u64)>,
        change: impl FnOnce(&mut TableSnapshot),
    ) -> Result<(), TableError> {
        self.collect();
        let mut published = self.published.lock().expect("wavetable lock poisoned");
        if expected_global.is_some_and(|revision| published.revision != revision)
            || expected_slot
                .is_some_and(|(slot, revision)| published.slot_revisions[slot] != revision)
        {
            return Err(TableError::StaleRevision);
        }
        let mut next = published.as_ref().clone();
        change(&mut next);
        // FFT analysis is performed on the publishing thread, never in the callback.
        for slot in 0..TABLE_SLOTS {
            if !Arc::ptr_eq(&next.slots[slot], &published.slots[slot]) {
                next.spectra[slot] = Arc::new(Spectrum::from_table(next.slots[slot].as_ref()));
            }
        }
        next.revision = next.revision.wrapping_add(1);
        let revision = next.revision;
        let next = Arc::new(next);
        *published = next.clone();
        // A superseded pending snapshot is destroyed on this producer thread.
        drop(self.pending.force_push(next));
        self.revision.store(revision, Ordering::Release);
        drop(published);
        // Concurrent producers may have filled the retirement queue after the
        // initial collection. Drain it again so a pending update can advance.
        self.collect();
        Ok(())
    }
}

impl TableStore {
    /// Create the persistence view before placing both handles in the plugin parameters.
    pub fn extra_handle(&self) -> ExtraTables {
        ExtraTables {
            core: self.core.clone(),
        }
    }

    /// Current editor view. Call only outside the audio callback.
    pub fn snapshot_bank(&self) -> Arc<TableSnapshot> {
        self.core.collect();
        self.core
            .published
            .lock()
            .expect("wavetable lock poisoned")
            .clone()
    }

    /// Read a slot and its matching revision atomically.
    pub fn snapshot_slot(&self, slot: usize) -> Option<(Arc<Wavetable>, u64)> {
        let bank = self.snapshot_bank();
        Some((bank.slots.get(slot)?.clone(), bank.slot_revisions[slot]))
    }

    /// Revision of one slot, for asynchronous edits and imports.
    pub fn slot_revision(&self, slot: usize) -> Option<u64> {
        let bank = self.core.published.lock().expect("wavetable lock poisoned");
        bank.slot_revisions.get(slot).copied()
    }

    /// The legacy table in slot zero.
    pub fn snapshot(&self) -> Arc<Wavetable> {
        self.snapshot_slot(0).expect("legacy slot exists").0
    }

    pub fn revision(&self) -> u64 {
        self.core.revision.load(Ordering::Acquire)
    }

    /// Publish an already built table if its slot has not changed.
    pub fn publish_slot_if_revision(
        &self,
        slot: usize,
        table: Wavetable,
        expected: Option<u64>,
    ) -> Result<(), TableError> {
        if slot >= TABLE_SLOTS {
            return Err(TableError::InvalidSlot);
        }
        let table = Arc::new(table);
        self.core
            .update(None, expected.map(|revision| (slot, revision)), |next| {
                next.slots[slot] = table;
                next.slot_revisions[slot] = next.slot_revisions[slot].wrapping_add(1);
            })
    }

    /// Replace all slots together, optionally checking the library revision.
    pub fn publish_slots_if_revision(
        &self,
        tables: [Wavetable; TABLE_SLOTS],
        expected: Option<u64>,
    ) -> Result<(), TableError> {
        let slots = tables.map(Arc::new);
        self.core.update(expected, None, |next| {
            next.slots = slots;
            for revision in &mut next.slot_revisions {
                *revision = revision.wrapping_add(1);
            }
        })
    }

    /// Build only the changed frame and reject edits racing with another publication.
    pub fn edit_slot_frame_if_revision(
        &self,
        slot: usize,
        index: usize,
        samples: &[f32],
        expected: Option<u64>,
    ) -> Result<(), TableError> {
        let (table, revision) = self.snapshot_slot(slot).ok_or(TableError::InvalidSlot)?;
        if expected.is_some_and(|expected| expected != revision) {
            return Err(TableError::StaleRevision);
        }
        let mut table = table.as_ref().clone();
        table.replace_frame(index, samples)?;
        self.publish_slot_if_revision(slot, table, Some(revision))
    }

    pub fn restore_slot_factory(&self, slot: usize) -> Result<(), TableError> {
        let table = factory_tables().get(slot).ok_or(TableError::InvalidSlot)?;
        self.publish_slot_if_revision(slot, table.as_ref().clone(), None)
    }

    pub fn restore_all_factory(&self) {
        self.core
            .update(None, None, |next| {
                next.slots = factory_tables().clone();
                for revision in &mut next.slot_revisions {
                    *revision = revision.wrapping_add(1);
                }
            })
            .expect("unconditional publication");
    }

    /// Compatibility helpers for the original slot-zero editor.
    pub fn restore_factory(&self) {
        self.restore_all_factory();
    }

    pub fn publish(&self, table: Wavetable) {
        let _ = self.publish_slot_if_revision(0, table, None);
    }

    pub fn publish_if_revision(&self, table: Wavetable, expected: Option<u64>) -> bool {
        let table = Arc::new(table);
        self.core
            .update(expected, None, |next| {
                next.slots[0] = table;
                next.slot_revisions[0] = next.slot_revisions[0].wrapping_add(1);
            })
            .is_ok()
    }

    pub fn edit_frame(&self, index: usize, samples: &[f32]) -> Result<(), TableError> {
        self.edit_slot_frame_if_revision(0, index, samples, None)
    }

    /// Audio-thread only. Ownership is moved to the retirement queue without dropping a table.
    /// If the queue is full, retain ownership and retry in the next block.
    pub fn take_bank(
        &self,
        current: &mut Arc<TableSnapshot>,
        fallback: &mut Option<Arc<TableSnapshot>>,
    ) {
        if let Some(old) = fallback.take()
            && let Err(old) = self.core.retired.push(old)
        {
            *fallback = Some(old);
            return;
        }
        if self.core.retired.is_full() {
            return;
        }
        if let Some(next) = self.core.pending.pop() {
            let old = std::mem::replace(current, next);
            if let Err(old) = self.core.retired.push(old) {
                *fallback = Some(old);
            }
        }
    }
}

fn build_persisted(frames: &[Vec<f32>]) -> Result<Wavetable, TableError> {
    if frames.is_empty() || frames.len() > dsp::wavetable::MAX_FRAMES {
        return Err(TableError::InvalidBank);
    }
    let frames: Vec<_> = frames.iter().map(Vec::as_slice).collect();
    Ok(Wavetable::from_frames(&frames)?)
}

fn frame_data(table: &Wavetable) -> Vec<Vec<f32>> {
    (0..table.len())
        .map(|i| table.frame(i).expect("valid frame").to_vec())
        .collect()
}

impl<'a> PersistentField<'a, Vec<Vec<f32>>> for TableStore {
    fn set(&self, frames: Vec<Vec<f32>>) {
        let Ok(table) = build_persisted(&frames) else {
            return;
        };
        // Legacy projects do not contain the extra field. Reset its slots before
        // that field is restored, if present, in the serialized BTreeMap.
        let _ = self.core.update(None, None, |next| {
            next.slots = factory_tables().clone();
            next.slots[0] = Arc::new(table);
            for revision in &mut next.slot_revisions {
                *revision = revision.wrapping_add(1);
            }
        });
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Vec<Vec<f32>>) -> R,
    {
        f(&frame_data(&self.snapshot()))
    }
}

impl<'a> PersistentField<'a, Vec<Vec<Vec<f32>>>> for ExtraTables {
    fn set(&self, tables: Vec<Vec<Vec<f32>>>) {
        if tables.len() != TABLE_SLOTS - 1 {
            return;
        }
        let Ok(tables) = tables
            .iter()
            .map(|frames| build_persisted(frames))
            .collect::<Result<Vec<_>, _>>()
        else {
            return;
        };
        let Ok(tables): Result<[Wavetable; TABLE_SLOTS - 1], _> = tables.try_into() else {
            return;
        };
        let _ = self.core.update(None, None, |next| {
            for (slot, table) in tables.into_iter().enumerate() {
                let slot = slot + 1;
                next.slots[slot] = Arc::new(table);
                next.slot_revisions[slot] = next.slot_revisions[slot].wrapping_add(1);
            }
        });
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Vec<Vec<Vec<f32>>>) -> R,
    {
        self.core.collect();
        let bank = self
            .core
            .published
            .lock()
            .expect("wavetable lock poisoned")
            .clone();
        let tables = bank.slots[1..]
            .iter()
            .map(|table| frame_data(table))
            .collect();
        f(&tables)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(value: f32) -> Wavetable {
        Wavetable::from_frames(&[&[value; 16]]).unwrap()
    }

    #[test]
    fn factory_slots_have_distinct_audio_and_restore_independently() {
        let store = TableStore::default();
        let original = store.snapshot_bank();
        for a in 0..TABLE_SLOTS {
            for b in a + 1..TABLE_SLOTS {
                let first = original.table(a).unwrap();
                let second = original.table(b).unwrap();
                let x = first.frame(first.len() - 1).unwrap();
                let y = second.frame(second.len() - 1).unwrap();
                assert!(
                    x.iter().zip(y).any(|(x, y)| (x - y).abs() > 0.1),
                    "slots {a} and {b}"
                );
            }
        }
        store.publish_slot_if_revision(2, flat(0.2), None).unwrap();
        store.restore_slot_factory(2).unwrap();
        assert_eq!(
            frame_data(store.snapshot_slot(2).unwrap().0.as_ref()),
            frame_data(original.table(2).unwrap())
        );
    }

    #[test]
    fn slot_edits_share_other_tables_and_do_not_mutate_audio() {
        let store = TableStore::default();
        let mut audio = store.snapshot_bank();
        let original = audio.clone();
        let (_, revision) = store.snapshot_slot(2).unwrap();
        store
            .edit_slot_frame_if_revision(2, 0, &[0.0; 16], Some(revision))
            .unwrap();
        let latest = store.snapshot_bank();
        assert!(Arc::ptr_eq(&original.slots[0], &latest.slots[0]));
        assert!(!Arc::ptr_eq(&original.slots[2], &latest.slots[2]));
        assert!(
            audio
                .table(2)
                .unwrap()
                .frame(0)
                .unwrap()
                .iter()
                .any(|v| v.abs() > 0.5)
        );
        let mut fallback = None;
        store.take_bank(&mut audio, &mut fallback);
        assert!(
            audio
                .table(2)
                .unwrap()
                .frame(0)
                .unwrap()
                .iter()
                .all(|v| *v == 0.0)
        );
        assert!(fallback.is_none());
        assert!(
            original
                .table(2)
                .unwrap()
                .frame(0)
                .unwrap()
                .iter()
                .any(|v| v.abs() > 0.5)
        );
    }

    #[test]
    fn stale_operations_cannot_overwrite_a_newer_slot() {
        let store = TableStore::default();
        let revision = store.slot_revision(1).unwrap();
        store
            .publish_slot_if_revision(1, flat(0.25), Some(revision))
            .unwrap();
        assert_eq!(
            store.publish_slot_if_revision(1, flat(0.75), Some(revision)),
            Err(TableError::StaleRevision)
        );
        assert_eq!(
            store.edit_slot_frame_if_revision(1, 0, &[0.75; 16], Some(revision)),
            Err(TableError::StaleRevision)
        );
        assert!(
            store
                .snapshot_slot(1)
                .unwrap()
                .0
                .frame(0)
                .unwrap()
                .iter()
                .all(|v| (*v - 0.25).abs() < 1e-6)
        );
        assert_eq!(
            store.publish_slot_if_revision(TABLE_SLOTS, flat(0.0), None),
            Err(TableError::InvalidSlot)
        );
        assert!(store.snapshot_slot(TABLE_SLOTS).is_none());
    }

    #[test]
    fn unrelated_slot_edits_do_not_invalidate_an_import() {
        let store = TableStore::default();
        let revision = store.slot_revision(2).unwrap();
        store.publish_slot_if_revision(1, flat(0.25), None).unwrap();
        store
            .publish_slot_if_revision(2, flat(0.75), Some(revision))
            .unwrap();
    }

    #[test]
    fn persistence_restores_all_slots_and_legacy_resets_extras() {
        let store = TableStore::default();
        for slot in 0..TABLE_SLOTS {
            store
                .publish_slot_if_revision(slot, flat(slot as f32 * 0.2), None)
                .unwrap();
        }
        let extra = store.extra_handle();
        let legacy_data = store.map(Clone::clone);
        let extra_data = extra.map(Clone::clone);
        let restored = TableStore::default();
        let restored_extra = restored.extra_handle();
        restored.set(legacy_data.clone());
        restored_extra.set(extra_data.clone());
        for slot in 0..TABLE_SLOTS {
            assert_eq!(
                frame_data(restored.snapshot_slot(slot).unwrap().0.as_ref()),
                frame_data(store.snapshot_slot(slot).unwrap().0.as_ref())
            );
        }
        let before = restored.revision();
        let mut invalid = extra_data;
        invalid[1][0][0] = f32::NAN;
        restored_extra.set(invalid);
        assert_eq!(restored.revision(), before);
        restored.set(legacy_data);
        assert!(
            restored
                .snapshot_slot(2)
                .unwrap()
                .0
                .frame(0)
                .unwrap()
                .iter()
                .any(|v| v.abs() > 0.5)
        );
    }

    #[test]
    fn plugin_state_roundtrip_restores_all_slots() {
        use nih_plug::prelude::Params;
        let params = crate::params::WaveParams::default();
        params
            .table
            .publish_slot_if_revision(3, flat(0.5), None)
            .unwrap();
        let state = params.serialize_fields();
        let restored = crate::params::WaveParams::default();
        let mut audio = restored.table.snapshot_bank();
        restored.deserialize_fields(&state);
        restored.table.take_bank(&mut audio, &mut None);
        assert!(
            audio
                .table(3)
                .unwrap()
                .frame(0)
                .unwrap()
                .iter()
                .all(|v| (*v - 0.5).abs() < 1e-6)
        );
    }

    #[test]
    fn rapid_publications_coalesce_and_keep_the_latest_bank() {
        let store = TableStore::default();
        let mut audio = store.snapshot_bank();
        let mut retired = None;
        for value in 1..=24 {
            store
                .publish_slot_if_revision(3, flat(value as f32 / 24.0), None)
                .unwrap();
        }
        store.take_bank(&mut audio, &mut retired);
        assert!(
            audio
                .table(3)
                .unwrap()
                .frame(0)
                .unwrap()
                .iter()
                .all(|v| (*v - 1.0).abs() < 1e-6)
        );
        assert!(retired.is_none());
    }

    #[test]
    fn full_retirement_queue_keeps_both_audio_owned_snapshots() {
        let store = TableStore::default();
        let mut audio = store.snapshot_bank();
        let original = audio.clone();
        store.publish_slot_if_revision(1, flat(0.75), None).unwrap();
        for _ in 0..store.core.retired.capacity() {
            assert!(store.core.retired.push(original.clone()).is_ok());
        }
        let mut fallback = Some(original.clone());
        store.take_bank(&mut audio, &mut fallback);
        assert!(Arc::ptr_eq(&audio, &original));
        assert!(Arc::ptr_eq(fallback.as_ref().unwrap(), &original));

        // Collection is done by a non-audio reader, allowing the next block to advance.
        drop(store.snapshot_bank());
        store.take_bank(&mut audio, &mut fallback);
        assert!(fallback.is_none());
        assert!(!Arc::ptr_eq(&audio, &original));
        assert!(
            audio
                .table(1)
                .unwrap()
                .frame(0)
                .unwrap()
                .iter()
                .all(|v| (*v - 0.75).abs() < 1e-6)
        );
    }
}
