// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use std::time::Duration;

#[test]
fn edge_scroll_refreshes_the_native_preview_and_stops_on_exit() {
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    app.paint(&mut canvas, None);
    let grid = app.pl_grid().expect("Playlist grid");
    let y = grid.cy();
    app.hover_file(PathBuf::from("scroll-preview.wav"));
    app.external_drop_move(grid.right() - 2.0, y);
    let start = app.playlist_drag_scroll_at.expect("edge scroll scheduled");
    let before = app
        .external_drop_preview
        .as_ref()
        .expect("placement preview")
        .tick;
    app.playlist_drag_scroll_tick(start + Duration::from_millis(40));
    assert!(app.scroll_get(Scroll::PlaylistX) > 0.0);
    assert!(app.external_drop_preview.as_ref().unwrap().tick > before);

    app.external_drop_move(grid.cx(), y);
    assert!(app.playlist_drag_scroll_at.is_none());
    app.external_drop_move(grid.right() - 2.0, y);
    assert!(app.playlist_drag_scroll_at.is_some());
    app.cancel_hovered_file();
    assert!(app.playlist_drag_scroll_at.is_none());
    assert!(app.external_drop_preview.is_none());
}

#[test]
fn pl_drag_move_auto_scrolls_diagonally_keeps_anchor_and_stops_on_exit_or_release() {
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    app.paint(&mut canvas, None);
    let grid = app.pl_grid().expect("Playlist grid");
    let clip = model::Clip::new(0, 96, 0, model::ClipSource::Pattern(0));
    app.drag = Some(Drag::Pl(crate::playlist::PlDrag::Move {
        x0: grid.cx(),
        y0: grid.cy(),
        anchor_tick: crate::playlist::PGeom::new(&app.state, grid).tick_at64(grid.cx()),
        orig: vec![(0, clip)],
        fresh: false,
    }));

    // Dragging past the right and bottom borders activates simultaneous X/Y auto-scroll.
    app.mouse_move(grid.right() + 10.0, grid.bottom() + 10.0);
    let start = app
        .playlist_drag_scroll_at
        .expect("diagonal edge scroll scheduled");
    app.playlist_drag_scroll_tick(start + Duration::from_millis(40));
    let (sx, sy) = app.state.playlist_scroll;
    assert!(sx > 0.0 && sy > 0.0, "scrolled diagonally: ({sx}, {sy})");

    // Drag anchor (x0, y0) was compensated by (-sx, -sy) so the clip remains anchored to the cursor.
    let Some(Drag::Pl(crate::playlist::PlDrag::Move { x0, y0, .. })) = app.drag else {
        panic!("expected active PlDrag::Move");
    };
    assert!((x0 - (grid.cx() - sx)).abs() < 1e-3);
    assert!((y0 - (grid.cy() - sy)).abs() < 1e-3);

    // Moving back inside the viewport stops auto-scroll immediately.
    app.mouse_move(grid.cx(), grid.cy());
    assert!(app.playlist_drag_scroll_at.is_none());

    // Moving back to the edge resumes, and releasing the mouse stops it.
    app.mouse_move(grid.right() - 2.0, grid.cy());
    assert!(app.playlist_drag_scroll_at.is_some());
    app.mouse_up();
    assert!(app.playlist_drag_scroll_at.is_none());
}

#[test]
fn fast_drag_velocity_accelerates_scroll_and_decays_smoothly() {
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    app.paint(&mut canvas, None);
    let grid = app.pl_grid().expect("Playlist grid");
    let clip = model::Clip::new(0, 96, 0, model::ClipSource::Pattern(0));
    app.drag = Some(Drag::Pl(crate::playlist::PlDrag::Move {
        x0: grid.cx(),
        y0: grid.cy(),
        anchor_tick: crate::playlist::PGeom::new(&app.state, grid).tick_at64(grid.cx()),
        orig: vec![(0, clip)],
        fresh: false,
    }));

    // Stationary at edge: baseline speed.
    app.mouse = (grid.right() - 2.0, grid.cy());
    app.drag_pointer_vel = (0.0, 0.0);
    let base_vx = app.drag_scroll_velocity().0;
    assert!(base_vx > 0.0);

    // Fast rightward flick: proportionally faster scroll speed.
    app.drag_pointer_vel = (3000.0, 0.0);
    let fast_vx = app.drag_scroll_velocity().0;
    assert!(
        fast_vx > base_vx * 4.0,
        "fast {fast_vx} should exceed base {base_vx}"
    );

    // Held stationary on tick: velocity boost decays smoothly toward baseline.
    app.update_playlist_drag_scroll();
    let start = app.playlist_drag_scroll_at.expect("scroll scheduled");
    app.playlist_drag_scroll_tick(start + Duration::from_millis(50));
    let decayed_vx = app.drag_scroll_velocity().0;
    assert!(decayed_vx < fast_vx && decayed_vx > base_vx);
}

#[test]
fn piano_note_drag_scrolls_and_keeps_its_anchor() {
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    app.state.wins[2].maxed = true;
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    app.paint(&mut canvas, None);
    let grid = app.piano_geom().expect("Piano roll grid").grid;
    let note = model::Note::step(0, 0);
    piano::pattern_mut(&mut app.state.session).notes = vec![note];
    app.drag = Some(Drag::NoteMove {
        x0: grid.cx(),
        y0: grid.cy(),
        orig: vec![(0, note)],
    });

    app.mouse_move(grid.right() + 10.0, grid.cy());
    let start = app.playlist_drag_scroll_at.expect("edge scroll scheduled");
    app.playlist_drag_scroll_tick(start + Duration::from_millis(40));
    let scroll = app.scroll_get(Scroll::PianoX);
    assert!(scroll > 0.0);
    let Some(Drag::NoteMove { x0, .. }) = app.drag else {
        panic!("note drag ended early")
    };
    assert!((x0 - (grid.cx() - scroll)).abs() < 1e-3);

    app.mouse_move(grid.cx(), grid.cy());
    assert!(app.playlist_drag_scroll_at.is_none());
    app.mouse_up();
}
