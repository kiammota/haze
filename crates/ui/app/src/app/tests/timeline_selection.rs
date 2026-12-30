// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Selection gestures retain their content coordinates when the viewport changes.

use super::*;

fn window_at(app: &mut App, win: Win, rect: Rect) {
    let window = &mut app.state.wins[win.slot().unwrap()];
    window.maxed = false;
    window.rect = rect;
}

fn selection_app(win: Win) -> (App, Canvas) {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![win];
    window_at(&mut app, win, Rect::new(230.0, 100.0, 1200.0, 650.0));
    (app, Canvas::new(1920, 1080, 1.0).unwrap())
}

fn begin_box(app: &mut App, start: (f32, f32), end: (f32, f32)) {
    app.mouse_move(start.0, start.1);
    app.mouse_down();
    app.mouse_move(end.0, end.1);
}

fn escape(app: &mut App) {
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
        false,
        false,
    );
}

fn assert_point_close(
    a: crate::timeline_selection::TimelinePoint,
    b: crate::timeline_selection::TimelinePoint,
) {
    assert!((a.tick - b.tick).abs() < 0.01, "{a:?} != {b:?}");
    assert!((a.lane - b.lane).abs() < 0.01, "{a:?} != {b:?}");
}

#[test]
fn playlist_box_follows_tracks_and_time_after_viewport_changes() {
    use crate::playlist::{self as pl, PGeom, PlTool};
    let (mut app, mut canvas) = selection_app(Win::Playlist);
    pl::arr_mut(&mut app.state.session).clips = [(128, 0), (256, 1), (900, 3)]
        .into_iter()
        .map(|(tick, track)| model::Clip::new(tick, 80, track, model::ClipSource::Pattern(1)))
        .collect();
    app.state.playlist.tool = PlTool::Select;
    app.state.playlist.sel = vec![2];
    frame(&mut app, &mut canvas, None);
    let grid = app.pl_grid().unwrap();
    let geom = PGeom::new(&app.state, grid);
    let start = (geom.x_of(64.0), geom.y_of(0) + 5.0);
    let end = (geom.x_of(400.0), geom.y_of(2) + 8.0);
    begin_box(&mut app, start, end);
    assert_eq!(app.state.playlist.sel, [0, 1]);
    let Some(pl::Overlay::Marquee(selection)) = app.state.playlist.overlay else {
        panic!("no box")
    };

    app.state.playlist_bar_w *= 1.7;
    app.state.playlist_scroll = (7.0, 10.0);
    app.state.playlist.row_h += 8.0;
    window_at(
        &mut app,
        Win::Playlist,
        Rect::new(280.0, 130.0, 1000.0, 550.0),
    );
    frame(&mut app, &mut canvas, None);
    let new_geom = PGeom::new(&app.state, app.pl_grid().unwrap());
    let rect = new_geom.selection_rect(selection);
    assert_point_close(new_geom.selection_point(rect.x, rect.y), selection.anchor);
    assert!(
        (rect.x - start.0).abs() > 10.0,
        "the anchor moves with the content"
    );
    assert_eq!(pl::clips_in_selection(&app.state, selection), [0, 1]);
    app.mouse_move(new_geom.x_of(450.0), new_geom.y_of(2) + 8.0);
    assert_eq!(app.state.playlist.sel, [0, 1]);
    escape(&mut app);
    assert_eq!(
        app.state.playlist.sel,
        [2],
        "cancel restores the previous selection"
    );
    assert!(app.state.playlist.overlay.is_none());
    app.mouse_up();

    begin_box(
        &mut app,
        (new_geom.x_of(64.0), new_geom.y_of(0) + 15.0),
        (new_geom.x_of(400.0), new_geom.y_of(2) + 8.0),
    );
    app.mouse_up();
    assert!(app.state.playlist.overlay.is_none());
    app.state.playlist_scroll = (500.0, 120.0);
    window_at(
        &mut app,
        Win::Playlist,
        Rect::new(250.0, 110.0, 1100.0, 620.0),
    );
    frame(&mut app, &mut canvas, None);
    assert_eq!(
        app.state.playlist.sel,
        [0, 1],
        "selection stays with clips after release and scrolling"
    );
}

#[test]
fn piano_box_follows_pitches_and_time_after_viewport_changes() {
    use crate::piano::{self, Tool, TOP_KEY};
    let (mut app, mut canvas) = selection_app(Win::PianoRoll);
    let channel = app.state.session.project.channels[0].index;
    let pattern = app.state.pattern();
    let notes = &mut app.state.session.project.project_mut_for_test().patterns[0].notes;
    *notes = [(128, 68), (256, 65), (900, 62)]
        .into_iter()
        .map(|(position, key)| model::Note {
            key,
            length: 80,
            ..model::Note::step(channel, position)
        })
        .collect();
    app.state.selected_channel = 0;
    app.state.piano.tool = Tool::Select;
    app.state.piano.scroll_y = (TOP_KEY - 70) as f32 * app.state.piano.row_h;
    app.state.piano.select(pattern, channel, vec![2]);
    frame(&mut app, &mut canvas, None);
    let geom = app.piano_geom().unwrap();
    let start = (geom.x_of(64.0), geom.y_of(69) + 3.0);
    let end = (geom.x_of(400.0), geom.y_of(63) + 3.0);
    begin_box(&mut app, start, end);
    assert_eq!(app.state.piano.selection(pattern, Some(channel)), [0, 1]);
    let Some(piano::Overlay::Marquee(selection)) = app.state.piano.overlay else {
        panic!("no box")
    };

    app.state.piano.px_per_beat *= 1.7;
    app.state.piano.row_h = 24.0;
    app.state.piano.scroll_y = (TOP_KEY - 70) as f32 * app.state.piano.row_h + 5.0;
    window_at(
        &mut app,
        Win::PianoRoll,
        Rect::new(280.0, 130.0, 1000.0, 550.0),
    );
    frame(&mut app, &mut canvas, None);
    let new_geom = app.piano_geom().unwrap();
    let rect = new_geom.selection_rect(selection);
    assert_point_close(new_geom.selection_point(rect.x, rect.y), selection.anchor);
    assert!(
        (rect.x - start.0).abs() > 10.0,
        "the anchor moves with the content"
    );
    assert_eq!(
        piano::notes_in_selection(&app.state, &new_geom, selection),
        [0, 1]
    );
    app.mouse_move(new_geom.x_of(450.0), new_geom.y_of(63) + 3.0);
    assert_eq!(app.state.piano.selection(pattern, Some(channel)), [0, 1]);
    escape(&mut app);
    assert_eq!(app.state.piano.selection(pattern, Some(channel)), [2]);
    assert!(app.state.piano.overlay.is_none());
    app.mouse_up();

    begin_box(
        &mut app,
        (new_geom.x_of(64.0), new_geom.y_of(69) + 3.0),
        (new_geom.x_of(400.0), new_geom.y_of(63) + 3.0),
    );
    app.mouse_up();
    assert!(app.state.piano.overlay.is_none());
    app.state.piano.scroll_x = 500.0;
    app.state.piano.scroll_y += 120.0;
    window_at(
        &mut app,
        Win::PianoRoll,
        Rect::new(250.0, 110.0, 1100.0, 620.0),
    );
    frame(&mut app, &mut canvas, None);
    assert_eq!(
        app.state.piano.selection(pattern, Some(channel)),
        [0, 1],
        "selection stays with notes after release"
    );
}
