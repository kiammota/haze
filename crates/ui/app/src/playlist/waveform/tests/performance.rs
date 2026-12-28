// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::rc::Rc;

use super::super::{
    cache::{Cache, MAX_BYTES, MAX_ENTRIES},
    Source,
};
use super::wave;

#[test]
fn visible_geometry_is_bounded_and_reused_across_gain_changes() {
    let wave = wave(&vec![(-0.1, 0.2); 1_000_000]);
    let source = Source { x0: -1_000_000.0, x1: 1_000_000.0, frame0: 0.0, frames_per_x: 32.0 };
    let mut cache = Cache::default();
    let a = cache.get(&wave, source, 0.0, 800.0, 1.0);
    let b = cache.get(&wave, source, 0.0, 800.0, 1.0);
    assert!(Rc::ptr_eq(&a, &b));
    // At high zoom a bin center can add one vertex between device pixels.
    assert!(a.len() <= 2 * 800 + 5);
    for i in 0..MAX_ENTRIES + 20 {
        cache.get(&wave, source, i as f64, i as f64 + 800.0, 1.0);
    }
    let (entries, bytes) = cache.usage();
    assert!(entries <= MAX_ENTRIES);
    assert!(bytes <= MAX_BYTES);
    let reloaded = cache.get(&wave, source, 0.0, 800.0, 1.0);
    assert!(!Rc::ptr_eq(&a, &reloaded), "old geometry is evicted");
}
