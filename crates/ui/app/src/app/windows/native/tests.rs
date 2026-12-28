// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

#[test]
fn detached_editors_keep_their_own_hit_regions() {
    let mut app = App::new(None);
    let mut main = Canvas::new(1600, 900, 1.0).unwrap();
    app.state.raise(Win::PianoRoll);
    app.paint(&mut main, None);
    let main_regions = (app.pl_grid, app.piano_grid, app.piano_panel);

    for w in [Win::Playlist, Win::PianoRoll] {
        app.state.detach_window(w);
        let (width, height) = app.state.detached_size(w).unwrap();
        let mut canvas = Canvas::new(width.round() as u32, height.round() as u32, 1.0).unwrap();
        app.paint_detached(w, &mut canvas);
        app.on_surface(w, |a| match w {
            Win::Playlist => assert!(a.pl_grid.is_some()),
            Win::PianoRoll => assert!(a.piano_grid.is_some() && a.piano_panel.is_some()),
            _ => unreachable!(),
        });
        assert_eq!((app.pl_grid, app.piano_grid, app.piano_panel), main_regions);
    }
}
