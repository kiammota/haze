// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

#[test]
fn consolidation_bounds_respect_selection_and_start_of_playlist() {
    use model::{Clip, ClipSource};
    let selected = [
        Clip::new(100, 80, 0, ClipSource::Pattern(1)),
        Clip::new(240, 50, 1, ClipSource::Channel(0)),
    ];
    assert_eq!(
        super::consolidation_span(None, &selected, false),
        Some((100, 290))
    );
    assert_eq!(
        super::consolidation_span(None, &selected, true),
        Some((0, 290))
    );
    assert_eq!(
        super::consolidation_span(Some((120, 200)), &selected, true),
        Some((0, 200))
    );
    assert_eq!(super::consolidation_span(None, &[], true), None);
}
use super::*;

mod large_ui_bench;

#[test]
fn gain_handle_hit_follows_visible_clip_after_scroll() {
    let mut app = app();
    let s = &mut app.state;
    s.session.project.project_mut_for_test().channels[0].kind = ChannelKind::AudioClip;
    s.playlist.tool = PlTool::Draw;
    let ch = s.session.project.channels[0].index;
    let c = Clip::new(0, 100_000, 0, ClipSource::Channel(ch));
    arr_mut(&mut s.session).clips = vec![c];
    let grid = Rect::new(200.0, 100.0, 500.0, 300.0);
    let full_width = PGeom::new(s, grid).body(&c).w;
    for scroll in [0.0, 100.0, full_width * 0.5, full_width - 250.0] {
        s.playlist_scroll.0 = scroll;
        let g = PGeom::new(s, grid);
        let body = g.body(&c);
        let visible = body.intersect(&grid);
        let (x, _) = gain_handle_pos(body, grid).unwrap();
        assert!((x - visible.cx()).abs() < 0.01);
        assert_eq!(
            handle_at(s, &g, 0, x, body.bottom() - 2.0),
            Some(Handle::Gain)
        );
    }
}

#[test]
fn gain_tooltip_follows_pointer_and_stays_in_grid() {
    let grid = Rect::new(200.0, 100.0, 500.0, 300.0);
    let a = gain_tooltip_rect((350.0, 200.0), grid);
    let b = gain_tooltip_rect((400.0, 230.0), grid);
    assert_eq!((b.x - a.x, b.y - a.y), (50.0, 30.0));
    let right = gain_tooltip_rect((698.0, 101.0), grid);
    assert!(right.right() < 698.0 && right.y >= grid.y);
    for mouse in [(0.0, 0.0), (698.0, 399.0), (900.0, 600.0)] {
        let r = gain_tooltip_rect(mouse, grid);
        assert_eq!(r.intersect(&grid), r);
    }
}

#[test]
fn clip_flash_keys_distinguish_individual_clip_instances() {
    let mut a = Clip::new(0, 384, 0, ClipSource::Channel(1));
    let mut b = Clip::new(384, 384, 1, ClipSource::Channel(1));
    assert_eq!(
        clip_flash_key(Some(1), &a),
        None,
        "unsettled clip id yields no flash key"
    );
    a.id = model::Id(10);
    b.id = model::Id(11);
    assert_ne!(
        clip_flash_key(Some(1), &a),
        clip_flash_key(Some(1), &b),
        "twins sharing a channel have distinct keys"
    );
    assert_ne!(
        clip_flash_key(Some(1), &a),
        clip_flash_key(Some(2), &a),
        "different arrangements have distinct keys"
    );
}

fn app() -> App {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    app
}

/// Offscreen CPU paint and input timings. Native presentation and monitor pacing require OS_FRAMES.
#[test]
#[ignore]
fn profile_playlist_frames() {
    let mut app = app();
    let many: Vec<_> = (0..20_000)
        .map(|i| {
            let source = if i % 3 == 0 {
                ClipSource::Channel(0)
            } else {
                ClipSource::Pattern(1)
            };
            Clip::new(i * 48, 24, (i % 24) as u16, source)
        })
        .collect();
    let c = many[0];
    arr_mut(&mut app.state.session).clips = many;
    let mut canvas = ui::Canvas::new(1600, 900, 1.0).unwrap();
    app.paint(&mut canvas, None);
    let grid = crate::views::playlist::grid_of(&app.state).expect("visible Playlist");
    let g = PGeom::new(&app.state, grid);
    let y = g.y_of(0) + 5.0;
    let drag = PlDrag::Move {
        x0: grid.x,
        y0: y,
        anchor_tick: g.tick_at64(grid.x),
        orig: vec![(0, c)],
        fresh: false,
    };
    app.state.playlist.snap = EditorSnap::Events;
    let mut input = Vec::new();
    let mut frames = Vec::new();
    for i in 0..30 {
        app.mouse = (grid.x + (i % 20) as f32 * 3.0, y);
        let start = std::time::Instant::now();
        drag_move(&mut app, drag.clone(), grid);
        input.push(start.elapsed().as_secs_f64() * 1000.0);
        let damage = app.take_damage();
        let start = std::time::Instant::now();
        if let Some(d) = damage {
            app.paint_region(&mut canvas, d.as_deref());
        }
        frames.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    input.sort_by(f64::total_cmp);
    frames.sort_by(f64::total_cmp);
    println!(
        "20k clips, offscreen ms: input p50 {:.3} p95 {:.3}, paint p50 {:.3} p95 {:.3} max {:.3}",
        input[15], input[28], frames[15], frames[28], frames[29]
    );
}

#[test]
#[ignore]
fn profile_playlist_drag() {
    let mut app = app();
    let grid = Rect::new(0.0, 0.0, 1000.0, 500.0);
    let many: Vec<_> = (0..20_000)
        .map(|i| Clip::new(i * 96, 48, (i % 32) as u16, ClipSource::Pattern(1)))
        .collect();
    let c = many[0];
    arr_mut(&mut app.state.session).clips = many;
    app.state.playlist.snap = EditorSnap::Events;
    let g = PGeom::new(&app.state, grid);
    let y = g.y_of(0) + 5.0;
    let drag = PlDrag::Move {
        x0: 10.0,
        y0: y,
        anchor_tick: g.tick_at64(10.0),
        orig: vec![(0, c)],
        fresh: false,
    };
    let mut times = Vec::new();
    for i in 0..300 {
        app.mouse = (10.0 + (i % 100) as f32, y);
        let start = std::time::Instant::now();
        drag_move(&mut app, drag.clone(), grid);
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "20k clips, Events snap, drag input ms p50 {:.3} p95 {:.3} max {:.3}",
        times[150], times[285], times[299]
    );
}

#[test]
fn moving_clips_previews_without_editing_until_release() {
    let mut app = app();
    let grid = Rect::new(0.0, 0.0, 1000.0, 500.0);
    let original = vec![
        Clip::new(0, 96, 0, ClipSource::Pattern(1)),
        Clip::new(192, 96, 1, ClipSource::Pattern(1)),
    ];
    arr_mut(&mut app.state.session).clips = original.clone();
    arr_begin(&mut app.state, ARRANGER_EDIT);
    let g = PGeom::new(&app.state, grid);
    let y = g.y_of(0) + 5.0;
    let d = PlDrag::Move {
        x0: 10.0,
        y0: y,
        anchor_tick: g.tick_at64(10.0),
        orig: original.iter().copied().enumerate().collect(),
        fresh: false,
    };
    app.alt = true;
    app.mouse = (10.0 + g.ppt * 48.0, y);
    drag_move(&mut app, d.clone(), grid);
    assert_eq!(clips(&app.state.session), original);
    assert_eq!(app.state.playlist.move_preview[&0].position, 48);
    assert_eq!(app.state.playlist.move_preview[&1].position, 240);
    drag_end(&mut app, d, grid);
    assert!(app.state.playlist.move_preview.is_empty());
    assert_eq!(clips(&app.state.session)[0].position, 48);
    assert_eq!(clips(&app.state.session)[1].position, 240);
}

#[test]
fn moving_outside_the_playlist_does_not_snap_to_hidden_clips() {
    let mut app = app();
    let grid = Rect::new(0.0, 0.0, 1000.0, 500.0);
    let original = Clip::new(0, 24, 0, ClipSource::Pattern(1));
    let neighbor = Clip::new(96, 24, 0, ClipSource::Pattern(1));
    arr_mut(&mut app.state.session).clips = vec![original, neighbor];
    app.state.playlist.snap = EditorSnap::Grid(Snap::Bar);
    let g = PGeom::new(&app.state, grid);
    let y = g.y_of(0) + 5.0;
    let drag = PlDrag::Move {
        x0: 10.0,
        y0: y,
        anchor_tick: g.tick_at64(10.0),
        orig: vec![(0, original)],
        fresh: false,
    };
    app.mouse = (10.0 + 92.0 * g.ppt, grid.bottom() + 100.0);
    drag_move(&mut app, drag, grid);
    assert_eq!(app.state.playlist.move_preview[&0].position, 92);
}

#[test]
fn free_time_does_not_attract_placed_clips_to_neighbor_edges() {
    let mut app = app();
    let s = &mut app.state;
    let grid = Rect::new(0.0, 0.0, 1000.0, 500.0);
    arr_mut(&mut s.session).clips = vec![Clip::new(96, 96, 0, ClipSource::Pattern(1))];
    let g = PGeom::new(s, grid);
    let near_end = 192.0 + 2.0 / f64::from(g.ppt);

    s.playlist.tempo_grid = true;
    assert_eq!(
        magnet_place_pos(s, &g, 0, near_end, 96.0, false),
        Some(192.0)
    );
    s.playlist.tempo_grid = false;
    assert_eq!(magnet_place_pos(s, &g, 0, near_end, 96.0, false), None);
    assert_eq!(snap_place_precise(s, &g, near_end, false), near_end);
}

#[test]
fn free_time_drag_preserves_fractional_positions_across_zoom_and_scroll() {
    for bar_width in [24.0, 120.0, 960.0, 3840.0] {
        let mut app = app();
        app.state.playlist.tempo_grid = false;
        app.state.playlist_bar_w = bar_width;
        app.state.playlist_scroll.0 = 137.0;
        let grid = Rect::new(0.0, 0.0, 1000.0, 500.0);
        let original = Clip::new(192, 96, 0, ClipSource::Pattern(1));
        arr_mut(&mut app.state.session).clips = vec![original];
        let g = PGeom::new(&app.state, grid);
        let y = g.y_of(0) + 5.0;
        let mut drag = PlDrag::Move {
            x0: 200.0,
            y0: y,
            anchor_tick: g.tick_at64(200.0),
            orig: vec![(0, original)],
            fresh: false,
        };
        // Auto-scroll shifts the drag anchor along with the content.
        app.state.playlist_scroll.0 += 20.0;
        drag.offset_scroll(20.0, 0.0);
        let target_delta = 0.375;
        app.mouse = ((180.0 + target_delta * f64::from(g.ppt)) as f32, y);
        drag_move(&mut app, drag.clone(), grid);
        let moved = app.state.playlist.move_preview[&0];
        let expected = 192.0 + (f64::from(app.mouse.0) - 180.0) / f64::from(g.ppt);
        assert!((moved.precise_range().0 - expected).abs() <= 1.0 / 65536.0);
        let current = PGeom::new(&app.state, grid);
        let screen_x = current.x64(moved.precise_range().0) as f32;
        assert!((current.tick_at64(screen_x) - expected).abs() * f64::from(g.ppt) < 0.01);
        drag_end(&mut app, drag, grid);
        assert_eq!(clips(&app.state.session)[0].subticks, moved.subticks);
    }
}

#[test]
fn free_time_drag_keeps_its_timeline_anchor_when_zoom_changes() {
    let mut app = app();
    app.state.playlist.tempo_grid = false;
    let grid = Rect::new(0.0, 0.0, 1000.0, 500.0);
    let original = Clip::new(192, 96, 0, ClipSource::Pattern(1));
    arr_mut(&mut app.state.session).clips = vec![original];
    let before = PGeom::new(&app.state, grid);
    let x0 = before.x64(original.precise_range().0) as f32;
    let anchor_tick = before.tick_at64(x0);
    let y = before.y_of(0) + 5.0;
    let drag = PlDrag::Move {
        x0,
        y0: y,
        anchor_tick,
        orig: vec![(0, original)],
        fresh: false,
    };

    app.state.playlist_bar_w *= 2.5;
    app.state.playlist_scroll.0 = 100.0;
    let after = PGeom::new(&app.state, grid);
    app.mouse = (after.x64(anchor_tick + 0.625) as f32, y);
    let expected = 192.0 + after.tick_at64(app.mouse.0) - anchor_tick;
    drag_move(&mut app, drag, grid);
    assert!(
        (app.state.playlist.move_preview[&0].precise_range().0 - expected).abs() <= 1.0 / 65536.0
    );
}

/// Consolidate's file takes the first free number, a gap left by a deleted render included, and never an existing
/// file; renders claiming at the same moment each get their own.
#[test]
fn consolidate_claims_a_free_file() {
    let dir = std::env::temp_dir().join(format!("os-consolidate-claim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Consolidated 1.wav"), b"one").unwrap();
    std::fs::write(dir.join("Consolidated 3.wav"), b"three").unwrap();
    assert_eq!(
        claim_consolidated(&dir).unwrap(),
        dir.join("Consolidated 2.wav")
    );
    assert_eq!(
        claim_consolidated(&dir).unwrap(),
        dir.join("Consolidated 4.wav")
    );
    assert_eq!(
        std::fs::read(dir.join("Consolidated 1.wav")).unwrap(),
        b"one"
    );
    assert_eq!(
        std::fs::read(dir.join("Consolidated 3.wav")).unwrap(),
        b"three"
    );
    let start = std::sync::Barrier::new(8);
    let mut got: Vec<PathBuf> = std::thread::scope(|t| {
        let hs: Vec<_> = (0..8)
            .map(|_| {
                t.spawn(|| {
                    start.wait();
                    claim_consolidated(&dir).unwrap()
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    got.sort();
    got.dedup();
    assert_eq!(got.len(), 8, "two renders claimed the same file");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A solo belongs to the arrangement it was made in: shown another one, soloing there starts afresh rather than
/// putting the first arrangement's track states on this one's tracks.
#[test]
fn a_solo_stays_with_its_arrangement() {
    use crate::prefs::{set_check, RESTORE_AFTER_SOLO};
    set_check(&RESTORE_AFTER_SOLO, true);
    let mut app = app();
    let s = &mut app.state;
    arr_mut(&mut s.session).tracks[3].enabled = false;
    toggle_solo(s, 0);
    let mut other = s
        .session
        .project
        .arrangement()
        .cloned()
        .expect("an arrangement");
    other.tracks.iter_mut().for_each(|t| t.enabled = true);
    other.number += 1;
    let n = other.number;
    s.session
        .project
        .project_mut_for_test()
        .arrangements
        .push(other);
    show_arrangement(s, n);
    toggle_solo(s, 5);
    assert!(
        arr_mut(&mut s.session)
            .tracks
            .iter()
            .enumerate()
            .all(|(k, t)| t.enabled == (k == 5)),
        "a fresh solo of track 5"
    );
    toggle_solo(s, 5);
    assert!(
        arr_mut(&mut s.session).tracks.iter().all(|t| t.enabled),
        "this arrangement's own states come back, track 3 on"
    );
}

fn sig(pos: u32, num: u8, den: u8) -> TimeMarker {
    TimeMarker {
        kind: TimeMarker::SIGNATURE,
        numerator: num,
        denominator: den,
        ..TimeMarker::new(pos, &format!("{num}/{den}"))
    }
}

fn lens(s: &State, to: u32) -> Vec<(i32, u32, u32)> {
    Bars::new(&s.session).lines(0, to)
}

#[test]
fn ruler_position_uses_the_nearest_grid_line() {
    let app = app();
    let mut s = app.state;
    s.playlist.snap = crate::snap::EditorSnap::Grid(Snap::Bar);
    let g = PGeom::new(&s, Rect::new(20.0, 0.0, 1000.0, 500.0));
    assert_eq!(song_position_at(&s, &g, g.x_of(300.0), false), 384);
    assert_eq!(song_position_at(&s, &g, g.x_of(300.0), true), 300);
}

#[test]
fn horizontal_scroll_extends_beyond_the_visible_end() {
    assert_eq!(scroll_extent(0.0, 0.0, 800.0, 40.0), 100.0);
    assert_eq!(scroll_extent(0.0, 4000.0, 800.0, 40.0), 136.0);
    assert_eq!(scroll_extent(250.0, 0.0, 800.0, 40.0), 266.0);
}

#[test]
fn horizontal_zoom_keeps_grid_subdivisions_readable() {
    let ppq = 960;
    assert_eq!(grid_ticks(ppq, BAR_W), ppq * 4);
    assert_eq!(grid_ticks(ppq, 600.0), ppq / 4);
    let ppt = f64::from(MAX_BAR_W) / f64::from(ppq * 4);
    let fine = grid_interval(Snap::Line, ppq, ppq * 4, ppt);
    assert!(fine < 1.0 && fine * ppt <= 1.0 && fine * ppt > 0.5);
    const { assert!(MIN_BAR_W < 4.0 && MAX_BAR_W > 600.0) };
}

#[test]
fn adaptive_snap_refines_audio_positions_without_changing_fixed_divisions() {
    let app = app();
    let mut s = app.state;
    let grid = Rect::new(0.0, 0.0, 1000.0, 500.0);
    s.playlist.snap = crate::snap::EditorSnap::Grid(Snap::Line);
    let mut previous = f64::INFINITY;
    for width in [BAR_W, 600.0, 7680.0, MAX_BAR_W] {
        s.playlist_bar_w = width;
        let g = PGeom::new(&s, grid);
        let unit = grid_interval(Snap::Line, g.ppq, g.ppq * 4, f64::from(g.ppt));
        assert!(unit < previous);
        previous = unit;
        let placed = snap_place_precise(&s, &g, 20.12345, false);
        assert!(((placed / unit).round() - placed / unit).abs() < 1e-8);
        assert_eq!(snap_place_precise(&s, &g, 20.12345, true), 20.12345);
    }
    let g = PGeom::new(&s, grid);
    let fixed = [
        (Snap::SixthStep, 24.0),
        (Snap::QuarterStep, 16.0),
        (Snap::ThirdStep, 12.0),
        (Snap::HalfStep, 8.0),
        (Snap::SixthBeat, 6.0),
        (Snap::QuarterBeat, 4.0),
        (Snap::ThirdBeat, 3.0),
        (Snap::HalfBeat, 2.0),
    ];
    for (sn, divisor) in fixed {
        s.playlist.snap = crate::snap::EditorSnap::Grid(sn);
        let unit = f64::from(g.ppq) / divisor;
        assert_eq!(grid_interval(sn, g.ppq, g.ppq * 4, f64::from(g.ppt)), unit);
        assert!((snap_place_precise(&s, &g, unit * 2.2, false) - unit * 2.0).abs() < 1e-8);
    }
}

#[test]
fn precise_snap_respects_cell_none_events_and_signature_boundaries() {
    let app = app();
    let mut s = app.state;
    s.playlist_bar_w = MAX_BAR_W;
    let g = PGeom::new(&s, Rect::new(0.0, 0.0, 1000.0, 500.0));
    s.playlist.snap = crate::snap::EditorSnap::Grid(Snap::Cell);
    let unit = grid_interval(Snap::Cell, g.ppq, g.ppq * 4, f64::from(g.ppt));
    assert!((snap_place_precise(&s, &g, unit * 2.9, false) - unit * 2.0).abs() < 1e-8);
    s.playlist.snap = crate::snap::EditorSnap::Grid(Snap::None);
    assert_eq!(snap_place_precise(&s, &g, 12.345, false), 12.345);
    s.playlist.snap = crate::snap::EditorSnap::Events;
    let mut c = Clip::new(20, 10, 0, ClipSource::Pattern(1));
    c.set_precise_range(20.25, 30.5);
    arr_mut(&mut s.session).clips = vec![c];
    assert_eq!(snap_place_precise(&s, &g, 20.26, false), 20.25);
    assert!(
        (super::clips::snap_edge_precise(&s, &g, 20.25, 0.03, false, &[0]) - 0.03).abs() < 1e-8
    );
    assert!((snap_place_precise(&s, &g, 40.123, false) - 40.123).abs() < 1e-8);
}

/// The playlist's bars are the project's (3/8: 144 ticks at PPQ 96), not always four beats; Snap > Bar and the
/// ruler's bar lines follow, and a time-signature marker of the arrangement starts bars of its own length.
#[test]
fn bars_follow_the_time_signature() {
    let mut app = app();
    let s = &mut app.state;
    assert_eq!(
        lens(s, 800),
        [(0, 0, 384), (1, 384, 384), (2, 768, 384)],
        "4/4"
    );
    assert_eq!(snap_ticks(s, Snap::Bar, 0.0), 384);
    // The project's bar: 3 beats of 2 steps = 3/8.
    s.session.project.project_mut_for_test().bar = Some((3, 2));
    assert_eq!(snap_ticks(s, Snap::Bar, 0.0), 144);
    assert_eq!(
        lens(s, 300),
        [(0, 0, 144), (1, 144, 144), (2, 288, 144)],
        "3/8"
    );
    let b = Bars::new(&s.session);
    assert_eq!(
        (
            b.floor(300),
            b.index(300),
            b.nearest(200.0),
            b.nearest(230.0)
        ),
        (288, 2, 144, 288)
    );
    // The snap itself: the nearest bar line, a quarter-bar unit counted from the bar's start.
    s.playlist.snap = crate::snap::EditorSnap::Grid(Snap::Bar);
    let g = PGeom::new(s, Rect::new(0.0, 0.0, 1000.0, 500.0));
    assert_eq!(snap_place(s, &g, 200.0, false), 144);
    assert_eq!(snap_place(s, &g, 230.0, false), 288);
    assert_eq!(snap_down(s, &g, 300.0, false), 288);
    s.playlist.snap = crate::snap::EditorSnap::Grid(Snap::Step);
    assert_eq!(
        snap_place(s, &g, 300.0, false),
        288 + 12,
        "a step is one quarter of the eighth-note beat in 3/8"
    );
    // 4/4 again, a 3/4 marker at bar 3 (tick 768): its bars are 288 ticks and count on from the 3rd.
    s.session.project.project_mut_for_test().bar = None;
    add_marker(&mut s.session, sig(768, 3, 4));
    assert_eq!(
        lens(s, 1400),
        [
            (0, 0, 384),
            (1, 384, 384),
            (2, 768, 288),
            (3, 1056, 288),
            (4, 1344, 288)
        ]
    );
    let b = Bars::new(&s.session);
    assert_eq!((b.floor(800), b.index(1100), b.index(100)), (768, 3, 0));
    s.playlist.snap = crate::snap::EditorSnap::Grid(Snap::Bar);
    assert_eq!(snap_place(s, &g, 1000.0, false), 1056);
    // A marker inside a bar cuts it short and starts new bars there; one at 0 sets the first bar.
    s.session
        .project
        .project_mut_for_test()
        .arrangement_mut()
        .unwrap()
        .markers
        .clear();
    add_marker(&mut s.session, sig(1000, 3, 4));
    assert_eq!(
        lens(s, 1290),
        [
            (0, 0, 384),
            (1, 384, 384),
            (2, 768, 232),
            (3, 1000, 288),
            (4, 1288, 288)
        ]
    );
    s.session
        .project
        .project_mut_for_test()
        .arrangement_mut()
        .unwrap()
        .markers
        .clear();
    add_marker(&mut s.session, sig(0, 5, 8));
    assert_eq!(lens(s, 500)[0], (0, 0, 240));
}

/// The clip brush (issue #381, as FL draws): a clicked clip is the template of the next clips of its source, its
/// window, fades and gain too, not its mute, group or selection; a resized clip, as it ends up, is one too. Picking
/// its source in the picker keeps only its length and window, and another source's clip is drawn fresh.
#[test]
fn drawn_clips_copy_the_last_clicked_clip() {
    let mut app = app();
    let grid = Rect::new(0.0, 0.0, 1000.0, 500.0);
    let s = &mut app.state;
    let ch = s.session.project.channels[1].index;
    let audio = ClipSource::Channel(ch);
    let mut t = Clip {
        window: Some((200.0, 1584.0)),
        muted: true,
        ..Clip::new(0, 288, 0, audio)
    };
    t.set_fade_in(Some((300.0, -4.8)));
    t.set_fade_out(Some((250.0, 0.0)));
    t.set_gain(1.3);
    t.set_group(2);
    t.playback.selected = true;
    let p = Clip {
        window: Some((96.0, 288.0)),
        ..Clip::new(0, 192, 2, ClipSource::Pattern(1))
    };
    arr_mut(&mut s.session).clips = vec![t, p];
    s.playlist.tool = PlTool::Draw;
    let g = PGeom::new(s, grid);
    let bar = g.bar_w;
    let press = |app: &mut App, x: f32, y: f32| {
        app.mouse = (x, y);
        press_grid(app, grid, false);
        if let Some(Drag::Pl(d)) = app.drag.take() {
            drag_end(app, d, grid);
        }
        clips(&app.state.session).len() - 1
    };
    let on = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let empty = |track: u16| (bar * 4.0 + 2.0, g.y_of(track) + 4.0);

    let (x, y) = on(g.clip_rect(&t));
    press(&mut app, x, y);
    assert_eq!(
        app.state.playlist.source,
        Some(audio),
        "the clicked clip's source is current"
    );
    let (x, y) = empty(1);
    let n = press(&mut app, x, y);
    let c = clips(&app.state.session)[n];
    assert_eq!(
        (c.source, c.track, c.length, c.window),
        (audio, 1, 288, Some((200.0, 1584.0))),
        "its length and window"
    );
    assert_eq!(
        (c.fade_in(), c.fade_out(), c.gain()),
        (t.fade_in(), t.fade_out(), 1.3),
        "its fades and gain"
    );
    assert!(
        !c.muted && c.group() == 0 && !c.playback.selected,
        "not its mute, group or selection"
    );
    assert_eq!(c.position, 4 * ref_bar(&app.state.session));

    // A clip showing its whole pattern: the clips drawn after the pattern grew show all of it as well.
    let whole = Clip::new(
        0,
        source_len(&app.state.session, ClipSource::Pattern(1)),
        7,
        ClipSource::Pattern(1),
    );
    arr_mut(&mut app.state.session).clips.push(whole);
    let (x, y) = on(g.clip_rect(&whole));
    press(&mut app, x, y);
    let two = 2 * ref_bar(&app.state.session).max(whole.length);
    let pat = app
        .state
        .session
        .project
        .project_mut_for_test()
        .patterns
        .iter_mut()
        .find(|p| p.number == 1)
        .expect("pattern 1");
    pat.length = Some(two);
    let (x, y) = empty(8);
    let n = press(&mut app, x, y);
    assert_eq!(
        clips(&app.state.session)[n].length,
        two,
        "the pattern's new length"
    );
    arr_mut(&mut app.state.session).clips.truncate(3);

    let (x, y) = on(g.clip_rect(&p));
    press(&mut app, x, y);
    let (x, y) = empty(3);
    let n = press(&mut app, x, y);
    let c = clips(&app.state.session)[n];
    assert_eq!(
        (c.source, c.length, c.window),
        (ClipSource::Pattern(1), 192, Some((96.0, 288.0))),
        "a pattern clip's window"
    );

    // The picker: the brush's source keeps its length and window; another source is drawn whole.
    pick_source(&mut app.state, audio);
    assert_eq!(
        app.state.playlist.brush, None,
        "another source's pick drops the brush"
    );
    let (x, y) = empty(4);
    let n = press(&mut app, x, y);
    let c = clips(&app.state.session)[n];
    assert_eq!(
        (c.length, c.window),
        (source_len(&app.state.session, audio), None),
        "a fresh clip"
    );
    let (x, y) = on(g.clip_rect(&clips(&app.state.session)[2]));
    press(&mut app, x, y);
    pick_source(&mut app.state, audio);
    let (x, y) = empty(5);
    let n = press(&mut app, x, y);
    let c = clips(&app.state.session)[n];
    assert_eq!(
        (c.length, c.window),
        (288, Some((200.0, 1584.0))),
        "the same source's pick keeps the length and window"
    );
    assert_eq!(
        (c.fade_in(), c.fade_out()),
        (None, None),
        "but not the fades"
    );

    // A resize (its press made the clip's source current): the clip as it ends up.
    let i = 3;
    let r = clips(&app.state.session)[i];
    app.state.playlist.source = Some(r.source);
    arr_mut(&mut app.state.session).clips[i].length = 96;
    drag_end(
        &mut app,
        PlDrag::ResizeR {
            x0: 0.0,
            orig: vec![(i, r)],
        },
        grid,
    );
    let (x, y) = empty(6);
    let n = press(&mut app, x, y);
    let c = clips(&app.state.session)[n];
    assert_eq!(
        (c.source, c.length),
        (ClipSource::Pattern(1), 96),
        "the resized clip's length"
    );
}

/// Rename... on an audio or automation clip renames its channel in the rack's name box; a pattern clip still edits
/// its pattern's name in place.
#[test]
fn renaming_a_channel_clip_renames_its_channel() {
    let mut app = app();
    let ch = app.state.session.project.channels[1].index;
    arr_mut(&mut app.state.session)
        .clips
        .push(Clip::new(0, 96, 0, ClipSource::Channel(ch)));
    let i = clips(&app.state.session).len() - 1;
    assert_eq!(run(&mut app, Cmd::ClipRename(i)), None);
    let b = app
        .state
        .pat_ui
        .name_box
        .as_mut()
        .expect("the channel's name box opens");
    assert_eq!(
        b.target,
        crate::patterns::BoxTarget::Rack(crate::rack::RBox::Channel(1))
    );
    b.text = "Vocals".into();
    crate::patterns::accept(&mut app.state);
    assert_eq!(
        app.state.session.project.channels[1].name.as_deref(),
        Some("Vocals")
    );
    assert_eq!(
        source_name(&app.state.session, ClipSource::Channel(ch)),
        "Vocals"
    );
}

#[test]
fn changing_a_sample_clip_colour_opens_the_channel_picker() {
    let mut app = app();
    let ch = app.state.session.project.channels[1].index;
    arr_mut(&mut app.state.session)
        .clips
        .push(Clip::new(0, 96, 0, ClipSource::Channel(ch)));
    let i = clips(&app.state.session).len() - 1;
    let menu = clip_menu(&app.state.session, i, 0.0, 0.0);
    assert_eq!(entry(&menu, "Change color...").cmd, Cmd::ClipChangeColor(i));
    assert_eq!(run(&mut app, Cmd::ClipChangeColor(i)), None);
    let picker = app
        .state
        .pat_ui
        .name_box
        .as_ref()
        .expect("the channel picker opens");
    assert_eq!(
        picker.target,
        crate::patterns::BoxTarget::Rack(crate::rack::RBox::Channel(1))
    );
    assert!(picker.palette);
}

/// TOOLS ▸ Lock / Unlock all tracks (Haze's design): a track whose clips share one source is locked to it
/// and Draw places that source there whatever is current; a track of mixed sources stays free; each is one undo
/// step, and one that changes nothing makes none.
#[test]
fn lock_tracks_to_their_clips() {
    let mut app = app();
    let s = &mut app.state;
    arr_mut(&mut s.session).clips.clear();
    let (p1, p2) = (ClipSource::Pattern(1), ClipSource::Pattern(2));
    arr_mut(&mut s.session).clips.extend([
        Clip::new(0, 96, 0, p1),
        Clip::new(384, 96, 0, p1),
        Clip::new(0, 96, 1, p1),
        Clip::new(96, 96, 1, p2),
    ]);
    s.playlist.source = Some(p2);
    let steps = s.session.history.len();
    assert_eq!(
        run(&mut app, Cmd::LockClips(true)).as_deref(),
        Some("Locked 1 track(s) to their clips; 1 with clips of several sources left unlocked")
    );
    let s = &mut app.state;
    assert_eq!(
        (
            track_info(&s.session, 0).unwrap().clip_lock,
            track_info(&s.session, 1).unwrap().clip_lock
        ),
        (Some(p1), None)
    );
    assert_eq!(
        (source_for(s, 0), source_for(s, 1), source_for(s, 2)),
        (p1, p2, p2)
    );
    let i = place(s, 0, 768);
    assert_eq!(
        clips(&s.session)[i].source,
        p1,
        "Draw on a locked track places its source"
    );
    let i = place(s, 2, 0);
    assert_eq!(clips(&s.session)[i].source, p2);
    assert_eq!(s.session.history.len(), steps + 1);
    assert_eq!(
        run(&mut app, Cmd::LockClips(false)).as_deref(),
        Some("Unlocked 1 track(s)")
    );
    assert!(
        track_info(&app.state.session, 0)
            .unwrap()
            .clip_lock
            .is_none()
    );
    let steps = app.state.session.history.len();
    assert_eq!(
        run(&mut app, Cmd::LockClips(false)).as_deref(),
        Some("No track is locked to a clip")
    );
    assert_eq!(
        app.state.session.history.len(),
        steps,
        "nothing to unlock: no step"
    );
    crate::history_ui::undo(&mut app.state);
    assert_eq!(
        track_info(&app.state.session, 0).unwrap().clip_lock,
        Some(p1),
        "undo brings the lock back"
    );
}

fn entry<'a>(m: &'a Popup, label: &str) -> &'a PItem {
    m.items
        .iter()
        .find(|i| i.label == label && !i.head)
        .expect(label)
}

/// The picker's Chokes itself is the rack's (ui/channel-rack.md §18): ticked while the channel cuts itself, ticking
/// takes the lowest free cut group, unticking clears it, and each is one undo step.
#[test]
fn picker_cut_itself() {
    let mut app = app();
    app.state.session.project.project_mut_for_test().channels[0].kind =
        model::ChannelKind::AudioClip;
    let ch = app.state.session.project.channels[0].index;
    let it = |app: &App| {
        entry(
            &pick_menu(&app.state.session, ch, 0.0, 0.0),
            "Chokes itself",
        )
        .clone()
    };
    assert!(it(&app).enabled);
    assert_eq!(it(&app).mark, Mark::Check(false));
    let cmd = it(&app).cmd;
    run(&mut app, cmd);
    let m = &app.state.session.project.channels[0].misc;
    assert_eq!((m.cut, m.cut_by), (1, 1));
    assert_eq!(it(&app).mark, Mark::Check(true));
    let cmd = it(&app).cmd;
    run(&mut app, cmd);
    let m = &app.state.session.project.channels[0].misc;
    assert_eq!((m.cut, m.cut_by), (0, 0));
    crate::history_ui::undo(&mut app.state);
    assert_eq!(it(&app).mark, Mark::Check(true), "one undo step");
}

/// Edit sample... (Haze's design): greyed without a sample; with one, the sample goes into Tesla on the
/// master track.
#[test]
fn picker_edit_sample_opens_tesla() {
    let mut app = app();
    app.state.session.plugins.effects = crate::plugins::builtin_effects();
    app.state.session.project.project_mut_for_test().channels[0].kind =
        model::ChannelKind::AudioClip;
    app.state.session.project.project_mut_for_test().channels[0].sample_path = None;
    let ch = app.state.session.project.channels[0].index;
    assert!(
        !entry(
            &pick_menu(&app.state.session, ch, 0.0, 0.0),
            "Edit sample..."
        )
        .enabled,
        "no sample"
    );
    let dir = std::env::temp_dir().join(format!("ls_edit_sample_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Tone.wav");
    let tone = haze_wave::sample::Sample::from_channels(
        44100,
        vec![vec![0.25; 4410], vec![-0.25; 4410]],
        haze_wave::sample::Format::Int16,
    );
    std::fs::write(
        &file,
        haze_wave::wav::write(&tone, haze_wave::wav::Depth::Own),
    )
    .unwrap();
    app.state.session.project.project_mut_for_test().channels[0].sample_path =
        Some(file.to_string_lossy().into_owned());
    let it = entry(
        &pick_menu(&app.state.session, ch, 0.0, 0.0),
        "Edit sample...",
    )
    .clone();
    assert!(it.enabled);
    assert_eq!(
        run(&mut app, it.cmd).as_deref(),
        Some("Tone.wav is in the audio editor")
    );
    let Some(crate::mixer::FxReq::Create {
        track: 0,
        state: Some(st),
        ..
    }) = app.state.session.fx_requests.last().cloned()
    else {
        panic!("{:?}", app.state.session.fx_requests)
    };
    let saved = haze_wave::state::from_plugin_state(&st).unwrap();
    assert_eq!((saved.sample.frames(), saved.sample.rate), (4410, 44100));
    assert_eq!(std::path::PathBuf::from(&saved.path), file);
    assert_eq!(
        app.state.session.project.channels[0].sample_path.as_deref(),
        Some(file.to_string_lossy().as_ref()),
        "the channel keeps its sample"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A channel's plugin window menu: Piano roll, Delete..., Rename, color and icon..., Change color... and Random
/// color are the rack's channel entries.
#[test]
fn channel_window_menu_entries() {
    use crate::app::Win;
    let mut app = app();
    let mut m = plugin_window_menu(1, false, 0.0, 0.0);
    fill_plugin_window_menu(&app.state, 1, &mut m);
    for label in [
        "Piano roll",
        "Delete...",
        "Rename, color and icon...",
        "Change color...",
        "Random color",
    ] {
        assert!(entry(&m, label).enabled, "{label}");
    }
    // Every entry of the menu's channel part works now.
    assert_eq!(
        entry(&m, "Link all parameters...").cmd,
        Cmd::Remote(crate::remote::RCmd::LinkAll(1))
    );
    assert_eq!(
        entry(&m, "Save channel state as...").cmd,
        Cmd::ChannelState(crate::channel_states::CsCmd::Save(1))
    );
    assert_eq!(
        entry(&m, "Browse channel states").cmd,
        Cmd::ChannelState(crate::channel_states::CsCmd::Browse)
    );
    assert_eq!(entry(&m, "Change icon...").children.len(), 1 + ICONS.len());
    run(&mut app, entry(&m, "Piano roll").cmd.clone());
    assert!(app.state.shown(Win::PianoRoll));
    assert_eq!(app.state.selected_channel, 1);
    let before = app.state.session.project.channels[1].color;
    run(&mut app, entry(&m, "Random color").cmd.clone());
    assert_ne!(app.state.session.project.channels[1].color, before);
    run(&mut app, entry(&m, "Rename, color and icon...").cmd.clone());
    assert!(app.state.pat_ui.name_box.is_some(), "the name box opens");
    app.state.pat_ui.name_box = None;
    run(&mut app, entry(&m, "Change color...").cmd.clone());
    assert!(
        app.state
            .pat_ui
            .name_box
            .as_ref()
            .is_some_and(|b| b.palette),
        "with its palette"
    );
    app.state.pat_ui.name_box = None;
    run(&mut app, entry(&m, "Delete...").cmd.clone());
    assert!(
        app.state.rack.pending_delete.is_some() || app.state.rack.delete_now.is_some(),
        "asks first"
    );
}

/// An effect slot's window menu: Replace ▸, Delete... and Rename, color and icon... act on that slot, whichever
/// mixer track is selected; the channel entries stay greyed.
#[test]
fn slot_window_menu_entries() {
    let mut app = app();
    app.state.session.plugins.effects = crate::plugins::builtin_effects();
    app.state.plugdb.rebuild(&app.state.session.plugins);
    let (t, k) = (3u16, 2u8);
    crate::edit::mixer::track_mut(&mut app.state.session, t)
        .unwrap()
        .slots[usize::from(k)] = Some(crate::plugins::new_slot("Test FX"));
    app.state.selected_mixer = 5;
    let key = crate::plugins::fx_key(t, k);
    let mut m = plugin_window_menu(key, false, 0.0, 0.0);
    fill_plugin_window_menu(&app.state, key, &mut m);
    // As in the original: no Piano roll and no Channel column.
    for label in [
        "Piano roll",
        "Save channel state as...",
        "Browse channel states",
        "Route to free mixer track",
    ] {
        assert!(!m.items.iter().any(|i| i.label == label), "{label}");
    }
    assert!(!m.items.iter().any(|i| i.col));
    assert_eq!(
        entry(&m, "Link all parameters...").cmd,
        Cmd::Remote(crate::remote::RCmd::LinkAll(key))
    );
    // Change icon... ▸: the slot's icon, its window's title draws it.
    let star = entry(&m, "Change icon...")
        .children
        .iter()
        .find(|i| i.label == "Star")
        .unwrap()
        .cmd
        .clone();
    run(&mut app, star);
    assert_eq!(
        window_icon(&app.state.session.project, key),
        Some(crate::icons::Icon::Star)
    );
    // Change color... ▸ and Random color: the slot's colour, on that slot.
    let change = entry(&m, "Change color...");
    assert!(change.enabled && change.children.len() > 1);
    let red = change
        .children
        .iter()
        .find(|i| i.cmd != Cmd::Nothing && i.label != change.children[0].label)
        .unwrap()
        .cmd
        .clone();
    run(&mut app, red);
    let c = crate::mixer::slot_colors_of(&app.state.session.project)
        .get(&(t, k))
        .copied();
    assert!(c.is_some(), "a colour on slot {k} of track {t}");
    run(&mut app, entry(&m, "Random color").cmd.clone());
    assert!(
        crate::mixer::slot_colors_of(&app.state.session.project)
            .get(&(t, k))
            .is_some_and(|&r| Some(r) != c)
    );
    app.state.selected_mixer = 5;
    // Replace: direct magnifying-glass item opening the plugin palette for this slot.
    let replace = entry(&m, "Replace").clone();
    assert!(
        replace.enabled
            && replace.children.is_empty()
            && replace.mark == Mark::Icon(crate::icons::Icon::Search)
    );
    run(&mut app, replace.cmd);
    let first_fx = app
        .state
        .plugdb
        .lists
        .fx
        .first()
        .expect("an effect")
        .label
        .clone();
    let Some(Cmd::SlotWin(3, inner)) = crate::plugin_palette::cmd_of(&app.state, &first_fx) else {
        panic!("an effect to pick")
    };
    assert!(
        matches!(
            *inner,
            Cmd::Plugin(crate::plugin_menu::PlugCmd::Effect { slot: Some(2), .. })
        ),
        "{inner:?}"
    );
    run(&mut app, entry(&m, "Rename, color and icon...").cmd.clone());
    assert_eq!(
        app.state.playlist.edit.as_ref().map(|e| e.target),
        Some(EditTarget::SlotName(t, k))
    );
    app.state.playlist.edit = None;
    run(&mut app, entry(&m, "Delete...").cmd.clone());
    assert!(
        crate::edit::mixer::track(&app.state.session, t)
            .unwrap()
            .slots[usize::from(k)]
        .is_none(),
        "the slot is cleared"
    );
    assert_eq!(app.state.selected_mixer, 5, "the selection stays");
    crate::history_ui::undo(&mut app.state);
    assert!(
        crate::edit::mixer::track(&app.state.session, t)
            .unwrap()
            .slots[usize::from(k)]
        .is_some(),
        "one undo step"
    );
}

/// Change icon... (Haze's design, ui/plugin-window.md "Change icon"): the picker's and the window menu's
/// submenu set the channel's icon, ticked there; the picker item and the clips draw it, it follows the channel when
/// rows move, None clears it.
#[test]
fn change_icon() {
    let mut app = app();
    app.state
        .session
        .control
        .settle(app.state.session.project.project_mut_for_test());
    app.state.session.project.project_mut_for_test().channels[0].kind =
        model::ChannelKind::AudioClip;
    let ch = app.state.session.project.channels[0].index;
    let menu = |app: &App| {
        entry(
            &pick_menu(&app.state.session, ch, 0.0, 0.0),
            "Change icon...",
        )
        .clone()
    };
    let m = menu(&app);
    assert!(m.enabled && m.children[0].label == "None" && m.children[0].mark == Mark::Check(true));
    let keys = m
        .children
        .iter()
        .find(|i| i.label == "Keys")
        .unwrap()
        .cmd
        .clone();
    run(&mut app, keys);
    assert_eq!(
        window_icon(&app.state.session.project, 0),
        Some(crate::icons::Icon::PianoRoll)
    );
    assert_eq!(
        menu(&app)
            .children
            .iter()
            .find(|i| i.label == "Keys")
            .unwrap()
            .mark,
        Mark::Check(true)
    );
    // The window menu shows the same choice.
    let mut w = plugin_window_menu(0, false, 0.0, 0.0);
    fill_plugin_window_menu(&app.state, 0, &mut w);
    assert_eq!(
        entry(&w, "Change icon...")
            .children
            .iter()
            .find(|i| i.label == "Keys")
            .unwrap()
            .mark,
        Mark::Check(true)
    );
    // It belongs to the channel, not the row.
    app.state
        .session
        .project
        .project_mut_for_test()
        .channels
        .swap(0, 1);
    assert_eq!(
        window_icon(&app.state.session.project, 1),
        Some(crate::icons::Icon::PianoRoll)
    );
    assert_eq!(window_icon(&app.state.session.project, 0), None);
    run(&mut app, Cmd::SetIcon(1, None));
    assert!(crate::playlist::icons(&app.state.session.project).is_empty());
}

/// The window menu's CPU entries (ui/plugin-window.md "CPU"): ticked from the plugin's switches, each flip one undo
/// step, for a plugin channel and an effect slot (whose switches follow it when it moves); greyed for a sampler.
#[test]
fn window_menu_cpu_switches() {
    let mut app = app();
    let menu = |app: &App, key: usize| {
        let mut m = plugin_window_menu(key, false, 0.0, 0.0);
        fill_plugin_window_menu(&app.state, key, &mut m);
        m
    };
    app.state
        .session
        .control
        .settle(app.state.session.project.project_mut_for_test());
    app.state.session.project.project_mut_for_test().channels[1].kind = model::ChannelKind::Sampler;
    for label in ["Allow threaded processing", "Auto-bypass when silent"] {
        assert!(
            !entry(&menu(&app, 1), label).enabled,
            "{label}: a sampler hosts no plugin"
        );
    }
    app.state.session.project.project_mut_for_test().channels[1].kind = model::ChannelKind::Plugin;
    let m = menu(&app, 1);
    assert_eq!(
        entry(&m, "Allow threaded processing").mark,
        Mark::Check(true)
    );
    assert_eq!(
        entry(&m, "Auto-bypass when silent").mark,
        Mark::Check(false)
    );
    run(&mut app, entry(&m, "Auto-bypass when silent").cmd.clone());
    let cpu = app.state.session.project.channels[1].misc.cpu;
    assert_eq!((cpu.threaded, cpu.smart_disable), (true, true));
    assert_eq!(
        entry(&menu(&app, 1), "Auto-bypass when silent").mark,
        Mark::Check(true)
    );
    assert!(
        crate::history::edit_label(&app.state.session, false)
            .to_lowercase()
            .contains("auto-bypass when silent"),
        "the step's name"
    );
    crate::history_ui::undo(&mut app.state);
    assert!(
        !app.state.session.project.channels[1].misc.cpu.smart_disable,
        "one undo step"
    );

    let (t, k) = (3u16, 2u8);
    crate::edit::mixer::track_mut(&mut app.state.session, t)
        .unwrap()
        .slots[usize::from(k)] = Some(crate::plugins::new_slot("Test FX"));
    let key = crate::plugins::fx_key(t, k);
    let cmd = entry(&menu(&app, key), "Allow threaded processing")
        .cmd
        .clone();
    run(&mut app, cmd);
    assert!(
        !crate::edit::mixer::track(&app.state.session, t)
            .unwrap()
            .slot_cpu[usize::from(k)]
        .threaded
    );
    assert_eq!(
        entry(&menu(&app, key), "Allow threaded processing").mark,
        Mark::Check(false)
    );
    app.state.selected_mixer = t;
    run(&mut app, Cmd::Mixer(crate::mixer::MCmd::SlotMove(k, 1)));
    let m = crate::edit::mixer::track(&app.state.session, t).unwrap();
    assert_eq!(
        (m.slot_cpu[2].threaded, m.slot_cpu[3].threaded),
        (true, false),
        "the switches follow the plugin"
    );
    crate::history_ui::undo(&mut app.state);
    crate::history_ui::undo(&mut app.state);
    assert!(
        crate::edit::mixer::track(&app.state.session, t)
            .unwrap()
            .slot_cpu
            .iter()
            .all(|c| c.threaded)
    );
}

#[test]
fn duplicate_multi_bar_selection_and_consecutive_steps() {
    let mut app = app();
    let s = &mut app.state;
    let bar = ref_bar(&s.session);
    let beat = bar / 4;
    let step = beat / 4;
    // Audio channel whose natural sample is longer than the cropped hi-hat clips.
    let ch = s.session.project.channels[1].index;
    s.session.project.project_mut_for_test().channels[1].kind = ChannelKind::AudioClip;
    let hat = ClipSource::Channel(ch);
    let mut orig = Vec::new();
    for k in 0..8u32 {
        let mut c = Clip {
            window: Some((0.0, 250.0)),
            ..Clip::new(k * beat, step, (k % 2) as u16, hat)
        };
        c.set_precise_range(f64::from(k * beat), f64::from(k * beat + step));
        orig.push(c);
    }
    arr_mut(&mut s.session).clips = orig;
    s.playlist.sel = (0..8).collect();
    // With Step snap, 2 bars minus 3 steps (last clip ends at 7*beat + step) duplicates immediately at 7*beat + step.
    s.playlist.snap = EditorSnap::Grid(Snap::Step);
    run(&mut app, Cmd::Duplicate);
    let all = clips(&app.state.session);
    assert_eq!(all.len(), 16);
    let first_end = 7 * beat + step;
    assert_eq!(all[8].position, first_end);
    assert_eq!(all[8].track, 0);
    assert_eq!(all[9].position, first_end + beat);
    assert_eq!(all[9].track, 1);
    assert_eq!(all[15].position, first_end + 7 * beat);
    assert_eq!(all[15].length, step);

    // Consecutive Ctrl+B continues seamlessly from the duplicated selection.
    run(&mut app, Cmd::Duplicate);
    let all = clips(&app.state.session);
    assert_eq!(all.len(), 24);
    assert_eq!(all[16].position, 2 * first_end);

    // With Bar snap, two full-bar-aligned bars duplicate at 2*bar and 4*bar even if subticks have tiny rounding.
    arr_mut(&mut app.state.session).clips.truncate(8);
    arr_mut(&mut app.state.session).clips[7]
        .set_precise_range(f64::from(7 * beat), f64::from(2 * bar) + 0.00001);
    app.state.playlist.sel = (0..8).collect();
    app.state.playlist.snap = EditorSnap::Grid(Snap::Bar);
    run(&mut app, Cmd::Duplicate);
    assert_eq!(clips(&app.state.session)[8].position, 2 * bar);
    run(&mut app, Cmd::Duplicate);
    assert_eq!(clips(&app.state.session)[16].position, 4 * bar);

    // Undo restores prior state cleanly.
    crate::history_ui::undo(&mut app.state);
    assert_eq!(clips(&app.state.session).len(), 16);
}

#[test]
fn cropped_clip_placement_preserves_crop_and_differs_from_browser_import() {
    let mut app = app();
    let grid = Rect::new(0.0, 0.0, 1200.0, 500.0);
    let wav = std::env::temp_dir().join(format!("haze-cropped-brush-{}.wav", std::process::id()));
    let samples = vec![0.25_f32; 44100 * 4];
    let mut w = std::io::BufWriter::new(std::fs::File::create(&wav).unwrap());
    engine::wav::write_f32_stereo(&mut w, 44100, &samples).unwrap();
    drop(w);
    let wav_str = wav.to_string_lossy().into_owned();

    let ci = add_audio_clip(&mut app.state, &wav_str, 0, 0).expect("audio clip added");
    let full_len = clips(&app.state.session)[ci].length;
    let src = clips(&app.state.session)[ci].source;
    let bar = ref_bar(&app.state.session);
    assert!(
        full_len > bar,
        "sample must be longer than the cropped clip"
    );

    // Edit gain, fades, and clip pitch/reverse, then slice the clip at 1 bar.
    {
        let c = &mut arr_mut(&mut app.state.session).clips[ci];
        c.set_gain(0.75);
        c.set_fade_in(Some((40.0, 0.0)));
        c.set_fade_out(Some((60.0, -2.0)));
        c.props.semitones = 3;
        c.props.reverse = true;
    }
    app.state.playlist.source = Some(src);
    app.state.playlist.overlay = Some(Overlay::Slice {
        tick: bar,
        t0: 0,
        t1: 0,
    });
    drag_end(&mut app, PlDrag::Slice { y0: 0.0 }, grid);
    assert_eq!(clips(&app.state.session).len(), 2);

    // Placing a new instance via Draw click on empty grid preserves crop, offsets, fades, gain, and props.
    app.state.playlist.tool = PlTool::Draw;
    let g = PGeom::new(&app.state, grid);
    app.mouse = (g.x_of((4 * bar) as f32) + 2.0, g.y_of(1) + 4.0);
    press_grid(&mut app, grid, false);
    if let Some(Drag::Pl(d)) = app.drag.take() {
        drag_end(&mut app, d, grid);
    }
    let placed_idx = clips(&app.state.session).len() - 1;
    let placed = clips(&app.state.session)[placed_idx];
    let cropped = clips(&app.state.session)[ci];
    assert_eq!(placed.source, src);
    assert_eq!(placed.length, cropped.length);
    assert_eq!(placed.window, cropped.window);
    assert_eq!(placed.props, cropped.props);
    assert_eq!(placed.gain(), cropped.gain());
    assert_eq!(placed.fade_in(), cropped.fade_in());
    assert_eq!(placed.fade_out(), cropped.fade_out());
    assert_ne!(placed.id.0, cropped.id.0);

    // Editing the new instance does not mutate the original cropped clip.
    arr_mut(&mut app.state.session).clips[placed_idx].set_gain(0.4);
    assert!((clips(&app.state.session)[ci].gain() - 0.75).abs() < 1e-4);

    // Painting with Paint tool also preserves the cropped brush instead of inserting full-length Clip::new.
    app.state.playlist.tool = PlTool::Paint;
    let paint_x = g.x_of((6 * bar) as f32) + 2.0;
    let paint_y = g.y_of(2) + 4.0;
    app.mouse = (paint_x, paint_y);
    press_grid(&mut app, grid, false);
    if let Some(Drag::Pl(d)) = app.drag.take() {
        let end_x = g.x_of((7 * bar) as f32) + 2.0;
        app.mouse = (end_x, paint_y);
        drag_move(&mut app, d.clone(), grid);
        drag_end(&mut app, d, grid);
    }
    let painted: Vec<Clip> = clips(&app.state.session)
        .iter()
        .copied()
        .filter(|c| c.track == 2)
        .collect();
    assert!(painted.len() >= 2, "painted multiple clips");
    for c in painted {
        assert_eq!(c.length, cropped.length);
        assert_eq!(c.window, cropped.window);
        assert_eq!(c.props, cropped.props);
    }

    // Importing the sample from the browser inserts the full original sample, independent of the cropped brush.
    let imported_idx = add_audio_clip(&mut app.state, &wav_str, 3, 0).expect("browser import");
    let imported = clips(&app.state.session)[imported_idx];
    assert_eq!(imported.length, full_len);
    assert_eq!(imported.window, None);
    let _ = std::fs::remove_file(&wav);
}

#[test]
fn paint_drag_supports_2d_tracks_prevents_gesture_overlaps_and_allows_explicit_reclick() {
    let mut app = app();
    let grid = Rect::new(0.0, 0.0, 1200.0, 500.0);
    let wav = std::env::temp_dir().join(format!("haze-paint-2d-{}.wav", std::process::id()));
    let samples = vec![0.25_f32; 44100 * 4];
    let mut w = std::io::BufWriter::new(std::fs::File::create(&wav).unwrap());
    engine::wav::write_f32_stereo(&mut w, 44100, &samples).unwrap();
    drop(w);
    let wav_str = wav.to_string_lossy().into_owned();

    let ci = add_audio_clip(&mut app.state, &wav_str, 0, 0).expect("audio clip added");
    let bar = ref_bar(&app.state.session);
    let beat = bar / 4;
    let src = clips(&app.state.session)[ci].source;
    app.state.playlist.source = Some(src);
    app.state.playlist.snap = EditorSnap::Grid(Snap::Beat);
    app.state.playlist.tool = PlTool::Paint;

    // Crop the clip to 1 beat so its effective duration is much shorter than the full sample.
    app.state.playlist.overlay = Some(Overlay::Slice {
        tick: beat,
        t0: 0,
        t1: 0,
    });
    drag_end(&mut app, PlDrag::Slice { y0: 0.0 }, grid);
    arr_mut(&mut app.state.session)
        .clips
        .retain(|c| c.position == 0);
    assert_eq!(clips(&app.state.session).len(), 1);
    let cropped = clips(&app.state.session)[0];

    // Customize track layout (collapsed group strip + scroll) to verify Y hit-testing respects both.
    arr_mut(&mut app.state.session).tracks[1].collapsed = true;
    arr_mut(&mut app.state.session).tracks[2].grouped = true;
    app.state.playlist_scroll = (10.0, 12.0);
    let g = PGeom::new(&app.state, grid);
    let center_of = |track: u16, tick: u32| {
        (
            g.x_of(tick as f32) + 2.0,
            g.y_of(track) + g.rows.height(track) * 0.5,
        )
    };

    // Press at (track 1, 2*bar), drag horizontally to 2*bar + 2*beat, vertically down to track 3,
    // diagonally to (track 4, 3*bar), then return back to (track 1, 2*bar).
    app.mouse = center_of(1, 2 * bar);
    press_grid(&mut app, grid, false);
    let move_to = |app: &mut App, pt: (f32, f32)| {
        app.mouse = pt;
        if let Some(Drag::Pl(d)) = app.drag.take() {
            drag_move(app, d, grid);
        }
    };
    move_to(&mut app, center_of(1, 2 * bar + 2 * beat));
    move_to(&mut app, center_of(3, 2 * bar + 2 * beat));
    move_to(&mut app, center_of(4, 3 * bar));
    move_to(&mut app, center_of(1, 2 * bar));
    if let Some(Drag::Pl(d)) = app.drag.take() {
        drag_end(&mut app, d, grid);
    }

    let painted: Vec<Clip> = clips(&app.state.session)[1..].to_vec();
    // Should have placed clips on tracks 1, 2, 3, 4 without any duplicates or intra-gesture overlaps.
    for t in 1..=4u16 {
        let mut on_t: Vec<Clip> = painted.iter().copied().filter(|c| c.track == t).collect();
        assert!(!on_t.is_empty(), "expected clips on track {t}");
        on_t.sort_by_key(|c| c.position);
        for w in on_t.windows(2) {
            assert!(
                w[0].precise_range().1 <= w[1].precise_range().0 + 1e-4,
                "no intra-gesture overlap on track {t}"
            );
        }
        for c in on_t {
            assert_eq!(c.length, cropped.length);
            assert_eq!(c.window, cropped.window);
        }
    }
    let count_after_drag = clips(&app.state.session).len();

    // Entire continuous Paint drag must be a single undo step.
    crate::history_ui::undo(&mut app.state);
    assert_eq!(clips(&app.state.session).len(), 1);
    crate::history_ui::redo(&mut app.state);
    assert_eq!(clips(&app.state.session).len(), count_after_drag);

    // After releasing, a new explicit click on empty grid near an existing clip allows intentional overlap.
    app.state.playlist.snap = EditorSnap::Grid(Snap::Step);
    // Stay outside the magnetic edge's resistance zone while overlapping the next clip.
    let position = 2 * bar - beat / 2;
    app.mouse = (g.x_of(position as f32), g.y_of(1) + g.rows.height(1) * 0.5);
    press_grid(&mut app, grid, false);
    if let Some(Drag::Pl(d)) = app.drag.take() {
        drag_end(&mut app, d, grid);
    }
    assert_eq!(clips(&app.state.session).len(), count_after_drag + 1);
    assert_eq!(clips(&app.state.session).last().unwrap().position, position);
    let _ = std::fs::remove_file(&wav);
}

#[test]
fn multi_track_shift_selection_movement_and_reset_to_default() {
    let mut app = app();
    let bar = ref_bar(&app.state.session);
    {
        let arr = arr_mut(&mut app.state.session);
        arr.tracks[1].name = Some("Drums".into());
        arr.tracks[1].color = Some(Rgb::new(0xa0, 0x40, 0x40));
        arr.tracks[1].opacity = 50;
        arr.tracks[1].grouped = true;
        arr.tracks[1].clip_lock = Some(ClipSource::Pattern(1));
        arr.tracks[2].name = Some("Bass".into());
        arr.tracks[2].color = Some(Rgb::new(0x48, 0x6c, 0xa4));
        arr.tracks[2].enabled = false;
        arr.tracks[2].collapsed = true;
        arr.tracks[2].link = model::TrackLink::audio(3);
        arr.tracks[3].name = Some("Lead".into());
        arr.clips = vec![
            Clip::new(0, bar, 1, ClipSource::Pattern(1)),
            Clip::new(bar, bar / 2, 2, ClipSource::Pattern(2)),
            Clip::new(2 * bar, bar, 3, ClipSource::Pattern(1)),
        ];
    }

    // Plain click on track 1, then Shift+click on track 2 selects [1, 2].
    press_header(&mut app, 1, false, (0.0, 0.0));
    assert_eq!(selected_tracks(&app.state), vec![1]);
    app.shift = true;
    press_header(&mut app, 2, false, (0.0, 0.0));
    app.shift = false;
    assert_eq!(selected_tracks(&app.state), vec![1, 2]);

    // Shift+Down moves [1, 2] -> [2, 3], preserving relative order, clips, and selection.
    shift_tracks(&mut app.state, 1);
    assert_eq!(selected_tracks(&app.state), vec![2, 3]);
    let arr = app.state.session.project.arrangement().unwrap();
    assert_eq!(arr.tracks[1].name.as_deref(), Some("Lead"));
    assert_eq!(arr.tracks[2].name.as_deref(), Some("Drums"));
    assert_eq!(arr.tracks[3].name.as_deref(), Some("Bass"));
    let clip_tracks: Vec<(u32, u16)> = arr.clips.iter().map(|c| (c.position, c.track)).collect();
    assert_eq!(clip_tracks, vec![(0, 2), (bar, 3), (2 * bar, 1)]);

    // Consecutive Shift+Up moves [2, 3] -> [1, 2], then [1, 2] -> [0, 1], and respects top bound.
    shift_tracks(&mut app.state, -1);
    assert_eq!(selected_tracks(&app.state), vec![1, 2]);
    shift_tracks(&mut app.state, -1);
    assert_eq!(selected_tracks(&app.state), vec![0, 1]);
    shift_tracks(&mut app.state, -1);
    assert_eq!(selected_tracks(&app.state), vec![0, 1]);
    assert_eq!(
        app.state.session.project.arrangement().unwrap().tracks[0]
            .name
            .as_deref(),
        Some("Drums")
    );
    assert_eq!(
        app.state.session.project.arrangement().unwrap().tracks[1]
            .name
            .as_deref(),
        Some("Bass")
    );

    // Undo restores the previous positions in one step per move.
    crate::history_ui::undo(&mut app.state);
    assert_eq!(
        app.state.session.project.arrangement().unwrap().tracks[1]
            .name
            .as_deref(),
        Some("Drums")
    );
    assert_eq!(
        app.state.session.project.arrangement().unwrap().tracks[2]
            .name
            .as_deref(),
        Some("Bass")
    );

    // Multi-track Reset to default: right-click menu on a selected track shows plural label and resets all selected
    // tracks in one undo step without deleting or moving their clips.
    app.state.playlist.track = 0;
    app.state.playlist.track_sel = vec![0, 1];
    let popup = track_menu(&app.state, 1, 0.0, 0.0);
    assert!(
        popup
            .items
            .iter()
            .any(|it| it.label == "Reset selected tracks to default")
    );
    run(&mut app, Cmd::TrackReset(1));
    let arr = app.state.session.project.arrangement().unwrap();
    for t in [0usize, 1usize] {
        assert_eq!(arr.tracks[t], PlaylistTrack::new(arr.tracks[t].number));
    }
    assert_eq!(arr.clips.len(), 3);
    assert_eq!(arr.clips[0].position, 0);
    assert_eq!(arr.clips[1].position, bar);

    // Undo restores the custom track settings in one step; Redo re-applies.
    crate::history_ui::undo(&mut app.state);
    let arr = app.state.session.project.arrangement().unwrap();
    assert_eq!(arr.tracks[1].name.as_deref(), Some("Drums"));
    assert_eq!(arr.tracks[1].opacity, 50);
    crate::history_ui::redo(&mut app.state);
    assert_eq!(
        app.state.session.project.arrangement().unwrap().tracks[1].name,
        None
    );

    // Single-track Reset to default.
    select_track_only(&mut app.state, 2);
    let popup = track_menu(&app.state, 2, 0.0, 0.0);
    assert!(
        popup
            .items
            .iter()
            .any(|it| it.label == "Reset track to default")
    );
    run(&mut app, Cmd::TrackReset(2));
    let arr = app.state.session.project.arrangement().unwrap();
    assert_eq!(arr.tracks[2], PlaylistTrack::new(arr.tracks[2].number));
    assert_eq!(arr.clips.len(), 3);
}
