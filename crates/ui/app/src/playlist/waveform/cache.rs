// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

use super::peaks::{Peak, Source};
use super::{columns, Wave};

pub(super) const MAX_ENTRIES: usize = 256;
pub(super) const MAX_BYTES: usize = 8 * 1024 * 1024;

struct Entry {
    wave: Weak<Wave>,
    key: [u64; 7],
    peaks: Rc<[Peak]>,
}

#[derive(Default)]
pub(super) struct Cache {
    entries: VecDeque<Entry>,
    bytes: usize,
}

impl Cache {
    pub(super) fn get(
        &mut self,
        wave: &Rc<Wave>,
        source: Source,
        left: f64,
        right: f64,
        scale: f64,
    ) -> Rc<[Peak]> {
        let key = [
            source.x0,
            source.x1,
            source.frame0,
            source.frames_per_x,
            left,
            right,
            scale,
        ]
        .map(f64::to_bits);
        let weak = Rc::downgrade(wave);
        if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.key == key && e.wave.ptr_eq(&weak))
        {
            let entry = self.entries.remove(i).unwrap();
            let peaks = Rc::clone(&entry.peaks);
            self.entries.push_front(entry);
            return peaks;
        }
        let peaks: Rc<[Peak]> = columns::sample(wave, source, left, right, scale).into();
        let size = std::mem::size_of_val(&*peaks);
        if size <= MAX_BYTES {
            if self.entries.len() >= MAX_ENTRIES || self.bytes + size > MAX_BYTES {
                let bytes = &mut self.bytes;
                self.entries.retain(|e| {
                    if e.wave.strong_count() > 0 {
                        true
                    } else {
                        *bytes = bytes.saturating_sub(std::mem::size_of_val(&*e.peaks));
                        false
                    }
                });
            }
            while (self.entries.len() >= MAX_ENTRIES || self.bytes + size > MAX_BYTES)
                && let Some(old) = self.entries.pop_back()
            {
                self.bytes = self
                    .bytes
                    .saturating_sub(std::mem::size_of_val(&*old.peaks));
            }
            self.bytes += size;
            self.entries.push_front(Entry {
                wave: weak,
                key,
                peaks: Rc::clone(&peaks),
            });
        }
        peaks
    }

    #[cfg(test)]
    pub(super) fn usage(&self) -> (usize, usize) {
        (self.entries.len(), self.bytes)
    }
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

pub(super) fn get(
    wave: &Rc<Wave>,
    source: Source,
    left: f64,
    right: f64,
    scale: f64,
) -> Rc<[Peak]> {
    CACHE.with(|cache| cache.borrow_mut().get(wave, source, left, right, scale))
}
