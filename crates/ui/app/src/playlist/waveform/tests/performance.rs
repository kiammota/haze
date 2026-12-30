// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::rc::Rc;

use super::super::{
    cache::{Cache, MAX_BYTES, MAX_ENTRIES},
    Source,
};
use super::wave;

/// Compare the former bounding-box repaint with separate damaged regions.
#[test]
#[ignore = "offscreen waveform repaint benchmark"]
fn profile_playhead_repaint_regions() {
    use std::time::Instant;

    use super::{colour, render, source, Canvas, Rect};

    let wave = wave(&vec![(-0.35, 0.5); 45_000]);
    let body = Rect::new(0.0, 20.0, 1500.0, 32.0);
    let map = source(1500.0, &wave);
    let mut canvas = Canvas::new(1500, 60, 1.0).unwrap();
    for x in [100.0, 700.0, 1300.0] {
        let measure = |canvas: &mut Canvas, separate: bool| {
            let started = Instant::now();
            for frame in 0..24 {
                let damage = [
                    Rect::new(0.0, 0.0, 20.0, 5.0),
                    Rect::new(x + frame as f32 * 0.75, 20.0, 24.0, 32.0),
                ];
                canvas.begin_region(&damage);
                if separate {
                    let regions: Vec<_> = canvas.paint_regions_in(body).collect();
                    for region in regions {
                        canvas.push_clip(region);
                        render(canvas, &wave, body, body, map, |_| 1.0, colour(), None);
                        canvas.pop_clip();
                    }
                } else {
                    render(canvas, &wave, body, body, map, |_| 1.0, colour(), None);
                }
            }
            started.elapsed().as_secs_f64() * 1000.0 / 24.0
        };
        let before = measure(&mut canvas, false);
        let after = measure(&mut canvas, true);
        println!(
            "playhead x={x:.0}: bounding box {before:.3} ms/frame, separate regions {after:.3} ms/frame"
        );
    }
}

#[test]
fn visible_geometry_is_bounded_and_reused_across_gain_changes() {
    let wave = wave(&vec![(-0.1, 0.2); 1_000_000]);
    let source = Source {
        x0: -1_000_000.0,
        x1: 1_000_000.0,
        frame0: 0.0,
        frames_per_x: 32.0,
    };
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
