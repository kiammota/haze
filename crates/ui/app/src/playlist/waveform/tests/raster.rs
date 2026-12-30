// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::{colour, render, signal, source, wave, Canvas, Rect};

#[test]
fn clip_repaint_with_distant_damage_matches_full_waveform() {
    use std::rc::Rc;

    use crate::app::App;
    use crate::playlist::{PGeom, Wave, waveform};
    use model::{ChannelKind, Clip, ClipSource};

    let mut app = App::new(None);
    let channel = &mut app.state.session.project.project_mut_for_test().channels[0];
    channel.kind = ChannelKind::AudioClip;
    channel.sample_path = Some("long-test.wav".into());
    let index = channel.index;
    let peaks = (0..45_000)
        .map(|i| {
            let level = ((i as f32 * 0.13).sin() * 0.4).abs() + 0.1;
            (-level, level)
        })
        .collect();
    app.state.session.samples.waves.borrow_mut().insert(
        "long-test.wav".into(),
        Some(Rc::new(Wave::new(48_000, 45_000 * 64, 64, peaks))),
    );
    app.state.playlist_bar_w = 400.0;
    let grid = PGeom::new(&app.state, Rect::new(0.0, 0.0, 1000.0, 80.0));
    let clip = Clip::new(0, 38_400, 0, ClipSource::Channel(index));
    let body = grid.body(&clip);
    let extent = (f64::from(body.x), f64::from(body.w));
    let mut full = Canvas::new(1000, 80, 1.0).unwrap();
    let mut partial = Canvas::new(1000, 80, 1.0).unwrap();
    waveform::render_clip(
        &mut full,
        &app.state.session,
        &grid,
        &clip,
        index,
        extent,
        body,
        colour(),
        None,
    );
    partial.begin_region(&[
        Rect::new(0.0, 0.0, 20.0, 3.0),
        Rect::new(700.0, body.y, 20.0, body.h),
    ]);
    waveform::render_clip(
        &mut partial,
        &app.state.session,
        &grid,
        &clip,
        index,
        extent,
        body,
        colour(),
        None,
    );
    let mut painted = false;
    for y in 0..80 {
        for x in 700..720 {
            let pixel = partial.pixmap.pixel(x, y).unwrap();
            painted |= pixel.alpha() > 0;
            assert_eq!(pixel, full.pixmap.pixel(x, y).unwrap(), "{x},{y}");
        }
    }
    assert!(painted, "the test must exercise the waveform");
    assert_eq!(
        partial
            .pixmap
            .pixel(350, body.y as u32 + 2)
            .unwrap()
            .alpha(),
        0
    );
}

#[test]
fn raster_is_clipped_to_the_body_at_all_gains_and_scales() {
    let wave = wave(&[(-0.7, 0.8), (-0.001, 0.002), (0.0, 0.0), (-0.5, 0.2)]);
    for scale in [1.0, 1.5, 2.0] {
        for db in [-36.0_f64, -12.0, 0.0, 12.0, 24.0, 36.0] {
            let mut c = Canvas::new(120, 60, scale).unwrap();
            let body = Rect::new(10.0, 15.0, 80.0, 20.0);
            render(
                &mut c,
                &wave,
                body,
                body,
                source(80.0, &wave),
                |_| 10.0_f64.powf(db / 20.0),
                colour(),
                None,
            );
            for y in 0..c.pixmap.height() {
                for x in 0..c.pixmap.width() {
                    let inside = (x as f32) >= 10.0 * scale
                        && (x as f32) < 90.0 * scale
                        && (y as f32) >= 15.0 * scale
                        && (y as f32) < 35.0 * scale;
                    if !inside {
                        assert_eq!(
                            c.pixmap.pixel(x, y).unwrap().alpha(),
                            0,
                            "{scale} {db} {x},{y}"
                        );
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
        let map = super::super::Source {
            x0: 8.0,
            x1: 308.0,
            ..map
        };
        let mut full = Canvas::new(320, 48, 1.0).unwrap();
        let mut partial = Canvas::new(320, 48, 1.0).unwrap();
        let gain = |_| 10.0_f64.powf(24.0 / 20.0);
        render(&mut full, &wave, body, body, map, gain, colour(), None);
        partial.push_clip(Rect::new(100.0, 0.0, 80.0, 48.0));
        render(&mut partial, &wave, body, body, map, gain, colour(), None);
        partial.pop_clip();
        for y in 0..48 {
            for x in 100..180 {
                assert_eq!(
                    full.pixmap.pixel(x, y),
                    partial.pixmap.pixel(x, y),
                    "{kind} {x},{y}"
                );
            }
        }
    }
    let wave = wave(&[(0.0, 0.0); 10]);
    let mut c = Canvas::new(100, 30, 1.0).unwrap();
    let body = Rect::new(0.0, 0.0, 100.0, 30.0);
    render(
        &mut c,
        &wave,
        body,
        body,
        source(100.0, &wave),
        |_| 1.0,
        colour(),
        None,
    );
    assert!((1..99).all(|x| c.pixmap.pixel(x, 15).unwrap().alpha() > 0));
    assert_eq!(c.pixmap.pixel(50, 4).unwrap().alpha(), 0);
}

#[test]
fn detailed_zoom_partial_repaint_matches_full() {
    let wave = wave(&[(-0.1, 0.4), (-0.9, 0.1), (-0.02, 0.03), (-0.2, 0.8)]);
    let body = Rect::new(8.0, 8.0, 300.0, 32.0);
    let map = super::super::Source {
        x0: 8.0,
        x1: 308.0,
        frame0: 0.0,
        frames_per_x: wave.frames as f64 / 300.0,
    };
    let mut full = Canvas::new(320, 48, 1.0).unwrap();
    let mut partial = Canvas::new(320, 48, 1.0).unwrap();
    render(
        &mut full,
        &wave,
        body,
        body,
        map,
        |x| 1.0 + x / 40.0,
        colour(),
        None,
    );
    partial.push_clip(Rect::new(100.0, 0.0, 80.0, 48.0));
    render(
        &mut partial,
        &wave,
        body,
        body,
        map,
        |x| 1.0 + x / 40.0,
        colour(),
        None,
    );
    partial.pop_clip();
    for y in 0..48 {
        for x in 100..180 {
            assert_eq!(
                full.pixmap.pixel(x, y),
                partial.pixmap.pixel(x, y),
                "{x},{y}"
            );
        }
    }
}

#[test]
fn one_sided_peaks_remain_visible_when_gain_exceeds_the_body() {
    let wave = wave(&[(0.5, 0.8), (-0.8, -0.5), (0.001, 0.002), (0.0, 0.0)]);
    let body = Rect::new(0.0, 0.0, 80.0, 20.0);
    let mut canvas = Canvas::new(80, 20, 1.0).unwrap();
    render(
        &mut canvas,
        &wave,
        body,
        body,
        source(80.0, &wave),
        |_| 10.0_f64.powf(36.0 / 20.0),
        colour(),
        None,
    );
    assert!(canvas.pixmap.pixel(10, 1).unwrap().alpha() > 0);
    assert!(canvas.pixmap.pixel(10, 8).unwrap().alpha() > 0);
    assert!(canvas.pixmap.pixel(30, 18).unwrap().alpha() > 0);
    assert!(canvas.pixmap.pixel(30, 12).unwrap().alpha() > 0);
    assert_eq!(canvas.pixmap.pixel(50, 1).unwrap().alpha(), 0);
    assert_eq!(canvas.pixmap.pixel(70, 1).unwrap().alpha(), 0);
}
