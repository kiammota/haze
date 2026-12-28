// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Window-body and resize hit regions for the internal compositor.

use crate::app::{Action, State, Ui, Win};
use ui::Rect;

/// Start of a Playlist / Mixer / Piano roll window: blocks clicks through it, and (once the
/// content is painted, so the zones sit on top) `resize_zones` adds its resize edges.
pub fn window_body(ui: &mut Ui, r: Rect) {
    ui.hit(r, Action::Swallow, "");
}

/// Resize edges of a floating window: thin strips along the sides and small corner squares,
/// reaching 3 px outside the window. Not for maximized or collapsed windows.
pub fn resize_zones(ui: &mut Ui, s: &State, win: Win, r: Rect) {
    let Some(ws) = s.window_state(win) else { return };
    if ws.maxed || ws.mini || !s.window_can_resize(win) {
        return;
    }
    use crate::app::{EDGE_B, EDGE_L, EDGE_R, EDGE_T};
    let (o, n, c) = (3.0, 2.0, 8.0);
    let hint = "Drag to resize";
    let (x0, x1, y0, y1) = (r.x, r.right(), r.y, r.bottom());
    for (z, e) in [
        (Rect::span(x0 - o, x0 + n, y0 + c, y1 - c), EDGE_L),
        (Rect::span(x1 - n, x1 + o, y0 + c, y1 - c), EDGE_R),
        (Rect::span(x0 + c, x1 - c, y0 - o, y0 + n), EDGE_T),
        (Rect::span(x0 + c, x1 - c, y1 - n, y1 + o), EDGE_B),
        (Rect::span(x0 - o, x0 + c, y0 - o, y0 + c), EDGE_L | EDGE_T),
        (Rect::span(x1 - c, x1 + o, y0 - o, y0 + c), EDGE_R | EDGE_T),
        (Rect::span(x0 - o, x0 + c, y1 - c, y1 + o), EDGE_L | EDGE_B),
        (Rect::span(x1 - c, x1 + o, y1 - c, y1 + o), EDGE_R | EDGE_B),
    ] {
        ui.hit(z, Action::WinResize(win, e), hint);
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{Action, App, Win};

    #[test]
    fn floating_windows_register_title_and_resize_hits() {
        let mut app = App::new(None);
        app.state.z.clear();
        app.state.raise(Win::Playlist);
        app.state.wins[0].maxed = false;
        app.state.wins[0].mini = false;
        let mut canvas = ui::Canvas::new(1600, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        assert!(app.hits.iter().any(|h| h.action == Action::WinDrag(Win::Playlist)));
        assert!(app.hits.iter().any(|h| matches!(h.action, Action::WinResize(Win::Playlist, _))));

        app.state.wins[0].maxed = true;
        app.paint(&mut canvas, None);
        assert!(!app.hits.iter().any(|h| matches!(h.action, Action::WinResize(Win::Playlist, _))));
    }
}
