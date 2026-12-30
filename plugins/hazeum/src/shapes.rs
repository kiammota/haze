// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Instance-local, persistent LFO curves. Edits and serialization happen off
//! the audio thread. The callback receives a bounded Copy snapshot without a
//! lock, allocation, or deferred destruction.

use std::sync::Mutex;

use crossbeam_queue::ArrayQueue;
use nih_plug::params::persist::PersistentField;

use crate::matrix::{LfoPoints, Point, MAX_POINTS};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShapeBank {
    pub lfos: [LfoPoints; 4],
}

impl ShapeBank {
    pub fn validate(&self) -> Result<(), &'static str> {
        for shape in &self.lfos {
            shape.validate()?;
        }
        Ok(())
    }
}

/// The editor owns the published version. The queue coalesces edits and
/// transfers a Copy value to the next audio callback.
pub struct ShapeStore {
    published: Mutex<ShapeBank>,
    pending: ArrayQueue<ShapeBank>,
}

impl Default for ShapeStore {
    fn default() -> Self {
        Self {
            published: Mutex::new(ShapeBank::default()),
            pending: ArrayQueue::new(1),
        }
    }
}

impl ShapeStore {
    /// Editor and persistence only.
    pub fn snapshot(&self) -> ShapeBank {
        *self.published.lock().expect("LFO shape lock poisoned")
    }

    /// Publish an entire validated bank. Intermediate edits may be coalesced.
    pub fn publish(&self, bank: ShapeBank) -> Result<(), &'static str> {
        bank.validate()?;
        let mut published = self.published.lock().expect("LFO shape lock poisoned");
        *published = bank;
        let _ = self.pending.force_push(bank);
        Ok(())
    }

    /// Audio callback only. No locks, allocations, or ownership of heap data.
    pub fn take(&self, current: &mut ShapeBank) {
        if let Some(next) = self.pending.pop() {
            *current = next;
        }
    }
}

// The host's persistent field uses ordinary arrays and vectors for JSON
// compatibility. Conversion and validation never run in the audio callback.
impl<'a> PersistentField<'a, Vec<Vec<[f32; 3]>>> for ShapeStore {
    fn set(&self, curves: Vec<Vec<[f32; 3]>>) {
        if curves.len() != 4 {
            return;
        }
        let mut bank = ShapeBank::default();
        for (shape, points) in bank.lfos.iter_mut().zip(curves) {
            if !(2..=MAX_POINTS).contains(&points.len()) {
                return;
            }
            shape.len = points.len() as u8;
            shape.points = [Point::default(); MAX_POINTS];
            for (dst, [x, y, curve]) in shape.points.iter_mut().zip(points) {
                *dst = Point { x, y, curve };
            }
        }
        let _ = self.publish(bank);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Vec<Vec<[f32; 3]>>) -> R,
    {
        let bank = self.snapshot();
        let curves = bank
            .lfos
            .iter()
            .map(|shape| {
                shape.points[..usize::from(shape.len)]
                    .iter()
                    .map(|p| [p.x, p.y, p.curve])
                    .collect()
            })
            .collect();
        f(&curves)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_shapes_are_validated_and_handed_off_without_mutating_the_old_snapshot() {
        let store = ShapeStore::default();
        let mut audio = store.snapshot();
        let old = audio;
        let mut edited = old;
        edited.lfos[2].points[1].y = 0.25;
        store.publish(edited).unwrap();
        assert_eq!(audio, old);
        let mut invalid = edited;
        invalid.lfos[0].points[1].x = f32::NAN;
        assert!(store.publish(invalid).is_err());
        assert_eq!(store.snapshot(), edited);
        store.take(&mut audio);
        assert_eq!(audio, edited);
        assert_eq!(old.lfos[2].points[1].y, 1.0);
    }

    #[test]
    fn persistent_curves_round_trip_and_invalid_input_is_atomic() {
        let store = ShapeStore::default();
        let mut bank = store.snapshot();
        bank.lfos[0].points[1].curve = -0.75;
        bank.lfos[3].len = 2;
        bank.lfos[3].points[1] = Point {
            x: 1.0,
            y: 0.5,
            curve: 0.0,
        };
        store.publish(bank).unwrap();
        let saved = store.map(Clone::clone);
        let restored = ShapeStore::default();
        restored.set(saved.clone());
        assert_eq!(restored.map(Clone::clone), saved);
        let before = restored.snapshot();
        let mut invalid = saved;
        invalid[0][1][0] = 0.0;
        restored.set(invalid);
        restored.set(vec![vec![]; 4]);
        assert_eq!(restored.snapshot(), before);
        let mut audio = ShapeBank::default();
        restored.take(&mut audio);
        assert_eq!(audio, before);
    }

    #[test]
    fn rapid_publications_coalesce_to_the_latest_bank() {
        let store = ShapeStore::default();
        let mut bank = store.snapshot();
        for value in [0.1, 0.2, 0.3] {
            bank.lfos[1].points[1].y = value;
            store.publish(bank).unwrap();
        }
        let mut audio = ShapeBank::default();
        store.take(&mut audio);
        assert_eq!(audio, bank);
    }
}
