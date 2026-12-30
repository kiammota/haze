// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Editor edits the host has not handed back yet. The sound uses the newest
//! edit until the host confirms it or changes the parameter independently.
//!
//! Each instance owns an append-only, paged address table. Writers serialize
//! off the audio thread and may allocate a page. Readers only use atomics.
//! Published pages and parameter addresses remain valid for the instance's
//! lifetime, so reading an edit never needs a lock or deferred destruction.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use nih_plug::prelude::*;

const PAGE_SLOTS: usize = 256;
// Keep probing short even when an instance has edited many parameters.
const PAGE_LIMIT: usize = PAGE_SLOTS / 2;
const ACTIVE: u64 = 1;
const BANK: u64 = 2;
const STAMP_FLAGS: u64 = ACTIVE | BANK;
const GENERATION: u64 = 4;
const EPSILON: f32 = 1e-7;

/// Two atomic banks let a writer prepare a new value without disturbing a
/// reader of the current value. The generation prevents a late host
/// confirmation from removing a newer edit with the same values.
struct Slot {
    address: AtomicUsize,
    stamp: AtomicU64,
    values: [AtomicU64; 2],
}

impl Slot {
    const fn new() -> Self {
        Self {
            address: AtomicUsize::new(0),
            stamp: AtomicU64::new(0),
            values: [AtomicU64::new(0), AtomicU64::new(0)],
        }
    }

    fn bank(stamp: u64) -> usize {
        usize::from(stamp & BANK != 0)
    }

    fn next_stamp(stamp: u64, bank: u64, active: bool) -> u64 {
        (stamp & !STAMP_FLAGS).wrapping_add(GENERATION) | bank | u64::from(active)
    }
}

/// Pages are added only by the control thread and never removed while readers
/// can access the instance. OnceLock::get does not wait for initialization.
struct Page {
    slots: [Slot; PAGE_SLOTS],
    used: AtomicUsize,
    next: OnceLock<Box<Page>>,
}

impl Page {
    const fn new() -> Self {
        Self {
            slots: [const { Slot::new() }; PAGE_SLOTS],
            used: AtomicUsize::new(0),
            next: OnceLock::new(),
        }
    }

    fn index(address: usize) -> usize {
        let mut hash = address >> 3;
        hash ^= hash >> 16;
        hash = hash.wrapping_mul(0x7feb_352d);
        hash ^= hash >> 15;
        hash = hash.wrapping_mul(0x846c_a68b);
        hash ^= hash >> 16;
        hash & (PAGE_SLOTS - 1)
    }

    fn find(&self, address: usize) -> Option<&Slot> {
        let start = Self::index(address);
        for offset in 0..PAGE_SLOTS {
            let slot = &self.slots[(start + offset) & (PAGE_SLOTS - 1)];
            match slot.address.load(Ordering::Acquire) {
                found if found == address => return Some(slot),
                0 => return None,
                _ => {}
            }
        }
        None
    }

    /// Called only by the serialized writer after checking the page limit.
    fn insert(&self, address: usize) -> &Slot {
        let start = Self::index(address);
        for offset in 0..PAGE_SLOTS {
            let slot = &self.slots[(start + offset) & (PAGE_SLOTS - 1)];
            if slot.address.load(Ordering::Relaxed) == 0 {
                slot.address.store(address, Ordering::Release);
                self.used.fetch_add(1, Ordering::Relaxed);
                return slot;
            }
        }
        unreachable!("a page below its occupancy limit has an empty slot")
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        // Avoid recursively destroying a long chain of pages.
        let mut next = self.next.take();
        while let Some(mut page) = next {
            next = page.next.take();
        }
    }
}

/// One plugin instance's pending editor edits.
pub struct LiveEdits {
    first: Page,
    /// Only control-thread writers use this mutex.
    writer: Mutex<()>,
    /// Includes an edit before it becomes visible and removes it after it is
    /// no longer visible. A zero count is therefore a safe reader fast path.
    active: AtomicUsize,
}

impl Default for LiveEdits {
    fn default() -> Self {
        Self {
            first: Page::new(),
            writer: Mutex::new(()),
            active: AtomicUsize::new(0),
        }
    }
}

impl LiveEdits {
    fn find(&self, address: usize) -> Option<&Slot> {
        if address == 0 {
            return None;
        }
        let mut page = &self.first;
        loop {
            if let Some(slot) = page.find(address) {
                return Some(slot);
            }
            page = page.next.get()?.as_ref();
        }
    }

    /// Called with the writer mutex held. Pages and addresses are never reused.
    fn find_or_insert(&self, address: usize) -> &Slot {
        assert_ne!(address, 0, "a parameter address must be nonzero");
        let mut page = &self.first;
        loop {
            if let Some(slot) = page.find(address) {
                return slot;
            }
            if page.used.load(Ordering::Relaxed) < PAGE_LIMIT {
                return page.insert(address);
            }
            page = page.next.get_or_init(|| Box::new(Page::new())).as_ref();
        }
    }

    /// Records an editor edit. Call from the control thread.
    pub fn set(&self, p: ParamPtr, norm: f32) {
        // SAFETY: callers hold pointers from a live params object.
        let host = unsafe { p.unmodulated_normalized_value() };
        self.set_at(param_addr(p), norm, host);
    }

    /// Discard all pending editor values when the control thread restores or
    /// resets host state. Concurrent readers may finish their current read,
    /// but cannot remove a later edit.
    pub fn clear(&self) {
        let _writer = self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut page = Some(&self.first);
        while let Some(current) = page {
            for slot in &current.slots {
                let stamp = slot.stamp.load(Ordering::SeqCst);
                if stamp & ACTIVE != 0 {
                    // A failed CAS means another reader already cleared this slot.
                    self.clear_slot(slot, stamp);
                }
            }
            page = current.next.get().map(Box::as_ref);
        }
    }

    fn set_at(&self, address: usize, norm: f32, host: f32) {
        let _writer = self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let changed = (norm - host).abs() > EPSILON;
        if !changed {
            if let Some(slot) = self.find(address) {
                loop {
                    let stamp = slot.stamp.load(Ordering::SeqCst);
                    if stamp & ACTIVE == 0 || self.clear_slot(slot, stamp) {
                        break;
                    }
                }
            }
            return;
        }

        let slot = self.find_or_insert(address);
        let value = (u64::from(host.to_bits()) << 32) | u64::from(norm.to_bits());
        loop {
            let stamp = slot.stamp.load(Ordering::SeqCst);
            let bank = (stamp ^ BANK) & BANK;
            slot.values[usize::from(bank != 0)].store(value, Ordering::SeqCst);
            let next = Slot::next_stamp(stamp, bank, true);
            let was_inactive = stamp & ACTIVE == 0;
            if was_inactive {
                self.active.fetch_add(1, Ordering::AcqRel);
            }
            if slot
                .stamp
                .compare_exchange(stamp, next, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                return;
            }
            if was_inactive {
                self.active.fetch_sub(1, Ordering::AcqRel);
            }
            // A reader confirmed the old edit. Publish against the new stamp.
        }
    }

    /// Clear only the exact edit the reader observed.
    fn clear_slot(&self, slot: &Slot, stamp: u64) -> bool {
        let next = Slot::next_stamp(stamp, stamp & BANK, false);
        if slot
            .stamp
            .compare_exchange(stamp, next, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.active.fetch_sub(1, Ordering::AcqRel);
            true
        } else {
            false
        }
    }

    /// Read a consistent edit, then sample the host. A concurrent publication
    /// invalidates the stamp, so its edit cannot be cleared by a stale reader.
    fn pending_norm(&self, address: usize, host: impl Fn() -> f32) -> Option<f32> {
        if self.active.load(Ordering::Acquire) == 0 {
            return None;
        }
        let slot = self.find(address)?;
        for _ in 0..3 {
            let stamp = slot.stamp.load(Ordering::SeqCst);
            if stamp & ACTIVE == 0 {
                return None;
            }
            let value = slot.values[Slot::bank(stamp)].load(Ordering::SeqCst);
            let base = f32::from_bits((value >> 32) as u32);
            let norm = f32::from_bits(value as u32);
            let host = host();
            if slot.stamp.load(Ordering::SeqCst) != stamp {
                continue;
            }
            if (host - base).abs() <= EPSILON && (host - norm).abs() > EPSILON {
                return Some(norm);
            }
            if self.clear_slot(slot, stamp) {
                return None;
            }
        }

        // Do not spin on a rapidly moving editor. Read the latest published
        // bank once more, leaving any confirmation to the next read.
        let stamp = slot.stamp.load(Ordering::SeqCst);
        if stamp & ACTIVE == 0 {
            return None;
        }
        let value = slot.values[Slot::bank(stamp)].load(Ordering::SeqCst);
        let base = f32::from_bits((value >> 32) as u32);
        let norm = f32::from_bits(value as u32);
        let host = host();
        ((host - base).abs() <= EPSILON && (host - norm).abs() > EPSILON).then_some(norm)
    }

    /// The normalised value the sound uses for this parameter.
    #[inline]
    pub fn norm(&self, p: ParamPtr) -> f32 {
        // SAFETY: callers hold pointers from a live params object.
        let host = || unsafe { p.unmodulated_normalized_value() };
        self.pending_norm(param_addr(p), host).unwrap_or_else(host)
    }

    /// The plain value the sound uses for this parameter. This path never locks
    /// or allocates, including when an editor is concurrently publishing.
    #[inline]
    pub fn value<P: Param>(&self, p: &P) -> P::Plain {
        match self.pending_norm(p as *const P as usize, || p.unmodulated_normalized_value()) {
            Some(norm) => p.preview_plain(norm),
            None => p.modulated_plain_value(),
        }
    }
}

/// The address a parameter's edits are keyed by.
fn param_addr(p: ParamPtr) -> usize {
    match p {
        ParamPtr::FloatParam(p) => p as usize,
        ParamPtr::IntParam(p) => p as usize,
        ParamPtr::BoolParam(p) => p as usize,
        ParamPtr::EnumParam(p) => p as usize,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    fn param() -> IntParam {
        IntParam::new("p", 0, IntRange::Linear { min: 0, max: 4 })
    }

    #[test]
    fn edits_sound_until_the_host_confirms_or_moves() {
        let live = LiveEdits::default();
        let p = param();
        let address = param_addr(p.as_ptr());
        live.set(p.as_ptr(), 0.5);
        assert_eq!(live.value(&p), 2);
        assert_eq!(live.norm(p.as_ptr()), 0.5);
        assert_eq!(live.pending_norm(address, || 0.5), None);
        assert_eq!(live.pending_norm(address, || 0.0), None);
        live.set_at(address, 0.75, 0.0);
        assert_eq!(live.pending_norm(address, || 0.25), None);
        assert_eq!(live.pending_norm(address, || 0.0), None);
        live.set_at(address, 0.75, 0.0);
        live.set_at(address, 0.0, 0.0);
        assert_eq!(live.pending_norm(address, || 0.0), None);
        assert_eq!(live.active.load(Ordering::Acquire), 0);
    }

    #[test]
    fn instances_are_independent_and_readers_never_take_the_writer_lock() {
        let (a, b) = (LiveEdits::default(), LiveEdits::default());
        let p = param();
        a.set(p.as_ptr(), 0.5);
        assert_eq!(b.value(&p), 0);
        b.set(p.as_ptr(), 1.0);
        let _writer = b.writer.lock().unwrap();
        assert_eq!(b.value(&p), 4);
        assert_eq!(b.norm(p.as_ptr()), 1.0);
        assert_eq!(a.value(&p), 2);
    }

    #[test]
    fn a_stale_confirmation_cannot_remove_a_republished_edit() {
        let live = LiveEdits::default();
        let address = 0x1000;
        live.set_at(address, 0.5, 0.0);
        let slot = live.find(address).unwrap();
        let stale = slot.stamp.load(Ordering::SeqCst);
        assert_eq!(live.pending_norm(address, || 0.25), None);
        live.set_at(address, 0.5, 0.0);
        assert!(!live.clear_slot(slot, stale));
        assert_eq!(live.pending_norm(address, || 0.0), Some(0.5));
        assert_eq!(live.active.load(Ordering::Acquire), 1);
    }

    #[test]
    fn pages_grow_without_dropping_edits() {
        let live = LiveEdits::default();
        let count = PAGE_LIMIT * 5 + 17;
        for i in 1..=count {
            live.set_at(i * 8, 0.5, 0.0);
        }
        assert!(live.first.next.get().is_some());
        assert_eq!(live.active.load(Ordering::Acquire), count);
        for i in 1..=count {
            assert_eq!(live.pending_norm(i * 8, || 0.0), Some(0.5));
            assert_eq!(live.pending_norm(i * 8, || 0.5), None);
        }
        assert_eq!(live.active.load(Ordering::Acquire), 0);
    }

    #[test]
    fn clear_discards_all_pages_without_losing_later_edits() {
        let live = LiveEdits::default();
        let count = PAGE_LIMIT + 17;
        for i in 1..=count {
            live.set_at(i * 8, 0.5, 0.0);
        }
        let slot = live.find(8).unwrap();
        let stale = slot.stamp.load(Ordering::SeqCst);
        thread::scope(|scope| {
            scope.spawn(|| {
                for i in (1..=count).cycle().take(count * 8) {
                    let _ = live.pending_norm(i * 8, || 0.0);
                }
            });
            live.clear();
        });
        for i in 1..=count {
            assert_eq!(live.pending_norm(i * 8, || 0.0), None);
        }
        assert_eq!(live.active.load(Ordering::Acquire), 0);
        live.set_at(8, 0.5, 0.0);
        assert!(!live.clear_slot(slot, stale));
        assert_eq!(live.pending_norm(8, || 0.0), Some(0.5));
    }

    #[test]
    fn concurrent_writers_and_readers_preserve_the_latest_edit() {
        let live = Arc::new(LiveEdits::default());
        live.set_at(8, 0.5, 0.0);
        thread::scope(|scope| {
            for norm in [0.25, 0.75] {
                let live = &live;
                scope.spawn(move || {
                    for _ in 0..20_000 {
                        live.set_at(8, norm, 0.0);
                    }
                });
            }
            for _ in 0..20_000 {
                let norm = live
                    .pending_norm(8, || 0.0)
                    .expect("an edit remains published");
                assert!([0.25, 0.5, 0.75].contains(&norm));
            }
        });
        live.set_at(8, 0.9, 0.0);
        assert_eq!(live.pending_norm(8, || 0.0), Some(0.9));
        assert_eq!(live.pending_norm(8, || 0.9), None);
        assert_eq!(live.active.load(Ordering::Acquire), 0);
    }
}
