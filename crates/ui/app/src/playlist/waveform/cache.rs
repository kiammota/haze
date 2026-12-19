use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

use super::peaks::{Peak, Source};
use super::{interpolation, Wave};

const MAX_ENTRIES: usize = 32;
const MAX_BYTES: usize = 2 * 1024 * 1024;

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
    pub(super) fn get(&mut self, wave: &Rc<Wave>, source: Source, left: f64, right: f64, scale: f64) -> Rc<[Peak]> {
        let key = [source.x0, source.x1, source.frame0, source.frames_per_x, left, right, scale].map(f64::to_bits);
        let weak = Rc::downgrade(wave);
        if let Some(i) = self.entries.iter().position(|e| e.key == key && e.wave.ptr_eq(&weak)) {
            let entry = self.entries.remove(i).unwrap();
            let peaks = Rc::clone(&entry.peaks);
            self.entries.push_front(entry);
            return peaks;
        }
        let peaks: Rc<[Peak]> = interpolation::sample(wave, source, left, right, scale).into();
        let size = std::mem::size_of_val(&*peaks);
        if size <= MAX_BYTES {
            while self.entries.len() >= MAX_ENTRIES || self.bytes + size > MAX_BYTES {
                let old = self.entries.pop_back().unwrap();
                self.bytes -= std::mem::size_of_val(&*old.peaks);
            }
            self.bytes += size;
            self.entries.push_front(Entry { wave: weak, key, peaks: Rc::clone(&peaks) });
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

pub(super) fn get(wave: &Rc<Wave>, source: Source, left: f64, right: f64, scale: f64) -> Rc<[Peak]> {
    CACHE.with(|cache| cache.borrow_mut().get(wave, source, left, right, scale))
}
