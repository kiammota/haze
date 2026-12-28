// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::{colour, render, signal, source, wave, Canvas, Rect};

#[test]
fn raster_is_clipped_to_the_body_at_all_gains_and_scales() {
    let wave = wave(&[(-0.7, 0.8), (-0.001, 0.002), (0.0, 0.0), (-0.5, 0.2)]);
    for scale in [1.0, 1.5, 2.0] {
        for db in [-36.0_f64, -12.0, 0.0, 12.0, 24.0, 36.0] {
            let mut c = Canvas::new(120, 60, scale).unwrap();
            let body = Rect::new(10.0, 15.0, 80.0, 20.0);
            render(&mut c, &wave, body, body, source(80.0, &wave), |_| 10.0_f64.powf(db / 20.0), colour(), None);
            for y in 0..c.pixmap.height() {
                for x in 0..c.pixmap.width() {
                    let inside = (x as f32) >= 10.0 * scale
                        && (x as f32) < 90.0 * scale
                        && (y as f32) >= 15.0 * scale
                        && (y as f32) < 35.0 * scale;
                    if !inside {
                        assert_eq!(c.pixmap.pixel(x, y).unwrap().alpha(), 0, "{scale} {db} {x},{y}");
                    }
                }
            }
        }
    }
}

#[test]
fn partial_repaint_matches_full_and_silence_has_a_continuous_center() {
    for kind in 0..4 {
        let wave = signal(kind, 96_000);
        let body = Rect::new(8.0, 8.0, 300.0, 32.0);
        let map = source(300.0, &wave);
        let map = super::super::Source { x0: 8.0, x1: 308.0, ..map };
        let mut full = Canvas::new(320, 48, 1.0).unwrap();
        let mut partial = Canvas::new(320, 48, 1.0).unwrap();
        let gain = |_| 10.0_f64.powf(24.0 / 20.0);
        render(&mut full, &wave, body, body, map, gain, colour(), None);
        partial.push_clip(Rect::new(100.0, 0.0, 80.0, 48.0));
        render(&mut partial, &wave, body, body, map, gain, colour(), None);
        partial.pop_clip();
        for y in 0..48 {
            for x in 100..180 {
                assert_eq!(full.pixmap.pixel(x, y), partial.pixmap.pixel(x, y), "{kind} {x},{y}");
            }
        }
    }
    let wave = wave(&[(0.0, 0.0); 10]);
    let mut c = Canvas::new(100, 30, 1.0).unwrap();
    let body = Rect::new(0.0, 0.0, 100.0, 30.0);
    render(&mut c, &wave, body, body, source(100.0, &wave), |_| 1.0, colour(), None);
    assert!((1..99).all(|x| c.pixmap.pixel(x, 15).unwrap().alpha() > 0));
    assert_eq!(c.pixmap.pixel(50, 4).unwrap().alpha(), 0);
}

#[test]
fn detailed_zoom_partial_repaint_matches_full() {
    let wave = wave(&[(-0.1, 0.4), (-0.9, 0.1), (-0.02, 0.03), (-0.2, 0.8)]);
    let body = Rect::new(8.0, 8.0, 300.0, 32.0);
    let map = super::super::Source { x0: 8.0, x1: 308.0, frame0: 0.0, frames_per_x: wave.frames as f64 / 300.0 };
    let mut full = Canvas::new(320, 48, 1.0).unwrap();
    let mut partial = Canvas::new(320, 48, 1.0).unwrap();
    render(&mut full, &wave, body, body, map, |x| 1.0 + x / 40.0, colour(), None);
    partial.push_clip(Rect::new(100.0, 0.0, 80.0, 48.0));
    render(&mut partial, &wave, body, body, map, |x| 1.0 + x / 40.0, colour(), None);
    partial.pop_clip();
    for y in 0..48 {
        for x in 100..180 {
            assert_eq!(full.pixmap.pixel(x, y), partial.pixmap.pixel(x, y), "{x},{y}");
        }
    }
}

#[test]
fn one_sided_peaks_remain_visible_when_gain_exceeds_the_body() {
    let wave = wave(&[(0.5, 0.8), (-0.8, -0.5), (0.001, 0.002), (0.0, 0.0)]);
    let body = Rect::new(0.0, 0.0, 80.0, 20.0);
    let mut canvas = Canvas::new(80, 20, 1.0).unwrap();
    render(&mut canvas, &wave, body, body, source(80.0, &wave), |_| 10.0_f64.powf(36.0 / 20.0), colour(), None);
    assert!(canvas.pixmap.pixel(10, 1).unwrap().alpha() > 0);
    assert!(canvas.pixmap.pixel(10, 8).unwrap().alpha() > 0);
    assert!(canvas.pixmap.pixel(30, 18).unwrap().alpha() > 0);
    assert!(canvas.pixmap.pixel(30, 12).unwrap().alpha() > 0);
    assert_eq!(canvas.pixmap.pixel(50, 1).unwrap().alpha(), 0);
    assert_eq!(canvas.pixmap.pixel(70, 1).unwrap().alpha(), 0);
}
