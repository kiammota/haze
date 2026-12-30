// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Sample banks are built and destroyed off the audio thread. The callback
//! exchanges snapshots using bounded queues and never locks the editor state.

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};

use crossbeam_queue::ArrayQueue;
use nih_plug::params::persist::PersistentField;

use super::sample::SampleBank;

pub const OSCILLATORS: usize = 3;

#[derive(Clone, Default)]
pub struct SourceSnapshot {
    pub banks: [SampleBank; OSCILLATORS],
    pub revisions: [u64; OSCILLATORS],
    /// Stable hashes of the encoded banks, computed off the audio thread.
    pub hashes: [u64; OSCILLATORS],
}

pub struct SourceStore {
    published: Mutex<Arc<SourceSnapshot>>,
    pending: ArrayQueue<Arc<SourceSnapshot>>,
    retired: ArrayQueue<Arc<SourceSnapshot>>,
    revision: AtomicU64,
}

impl Default for SourceStore {
    fn default() -> Self {
        Self {
            published: Mutex::new(Arc::default()),
            pending: ArrayQueue::new(1),
            retired: ArrayQueue::new(4),
            revision: AtomicU64::new(0),
        }
    }
}

impl SourceStore {
    fn collect(&self) {
        while let Some(old) = self.retired.pop() {
            drop(old);
        }
    }

    /// Editor and persistence only.
    pub fn snapshot(&self) -> Arc<SourceSnapshot> {
        self.collect();
        self.published.lock().expect("source lock poisoned").clone()
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Replace one oscillator's bank if the editor has not changed it since
    /// the operation began. Sample decoding happens before this call.
    pub fn publish_slot(
        &self,
        index: usize,
        bank: SampleBank,
        expected: Option<u64>,
    ) -> Result<(), &'static str> {
        if index >= OSCILLATORS {
            return Err("Invalid oscillator");
        }
        self.collect();
        let mut published = self.published.lock().expect("source lock poisoned");
        if expected.is_some_and(|revision| revision != self.revision()) {
            return Err("Source changed during the operation");
        }
        let mut next = published.as_ref().clone();
        next.hashes[index] = bank_hash(&bank);
        next.banks[index] = bank;
        next.revisions[index] = next.revisions[index].wrapping_add(1);
        self.publish_locked(&mut published, next);
        Ok(())
    }

    pub fn publish_all(&self, banks: [SampleBank; OSCILLATORS]) {
        self.collect();
        let mut published = self.published.lock().expect("source lock poisoned");
        let revisions = published.revisions.map(|revision| revision.wrapping_add(1));
        let hashes = banks.each_ref().map(bank_hash);
        self.publish_locked(
            &mut published,
            SourceSnapshot {
                banks,
                revisions,
                hashes,
            },
        );
    }

    fn publish_locked(&self, published: &mut Arc<SourceSnapshot>, next: SourceSnapshot) {
        let next = Arc::new(next);
        *published = next.clone();
        // Superseded pending data is destroyed on the publishing thread.
        drop(self.pending.force_push(next));
        self.revision.fetch_add(1, Ordering::Release);
    }

    /// Audio thread only. Retain ownership if the retirement queue is full.
    pub fn take(
        &self,
        current: &mut Arc<SourceSnapshot>,
        fallback: &mut Option<Arc<SourceSnapshot>>,
    ) {
        if let Some(old) = fallback.take()
            && let Err(old) = self.retired.push(old)
        {
            *fallback = Some(old);
            return;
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

fn bank_hash(bank: &SampleBank) -> u64 {
    if bank.zones().is_empty() {
        return 0;
    }
    let mut hash = blake3::Hasher::new();
    for zone in bank.zones() {
        let spec = zone.spec();
        hash.update(&zone.pcm_hash().to_le_bytes());
        hash.update(&[spec.key_low, spec.key_high, spec.root_key, spec.channels]);
        hash.update(&spec.sample_rate.to_bits().to_le_bytes());
        hash.update(&spec.velocity_low.to_bits().to_le_bytes());
        hash.update(&spec.velocity_high.to_bits().to_le_bytes());
        if let Some(range) = &spec.loop_range {
            hash.update(&(range.start as u64).to_le_bytes());
            hash.update(&(range.end as u64).to_le_bytes());
        } else {
            hash.update(&u64::MAX.to_le_bytes());
        }
    }
    let hash = hash.finalize();
    u64::from_le_bytes(hash.as_bytes()[..8].try_into().expect("eight hash bytes"))
}

// Host state is plain bytes. Parsing, allocation and validation are performed
// outside the callback, and a corrupt bank never partially replaces state.
impl<'a> PersistentField<'a, Vec<Vec<u8>>> for SourceStore {
    fn set(&self, bytes: Vec<Vec<u8>>) {
        let Ok(banks) = bytes
            .iter()
            .map(|bytes| SampleBank::decode(bytes))
            .collect::<Result<Vec<_>, _>>()
        else {
            return;
        };
        let Ok(banks) = banks.try_into() else { return };
        self.publish_all(banks);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Vec<Vec<u8>>) -> R,
    {
        let snapshot = self.snapshot();
        let bytes = snapshot
            .banks
            .iter()
            .map(|bank| bank.encode().expect("validated sample bank"))
            .collect();
        f(&bytes)
    }
}
