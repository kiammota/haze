// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared decorations for windows composed into the main surface.

use crate::app::{Action, State, Ui, Win};
use ui::{kit, Color, Rect};

/// Minimize / maximize / close buttons from `x0` at the title bar of a window at top `y`.
pub fn window_buttons(
    ui: &mut Ui,
    s: &State,
    win: Win,
    x0: f32,
    y: f32,
    _normal: Color,
    _hover: Color,
) {
    let maximize = s.window_can_maximize(win);
    let (mut hovered, mut down) = (None, None);
    for (i, (hint, action)) in [
        ("Minimize window", Action::MinWin(win)),
        ("Maximize / restore window", Action::MaxWin(win)),
        ("Close window", Action::CloseWin(win)),
    ]
    .into_iter()
    .enumerate()
    {
        let b = Rect::new(x0 + i as f32 * 19.5, y + 3.0, 17.0, 17.0);
        if i == 1 && !maximize {
            ui.hit(b, Action::Swallow, "This editor has a fixed size");
        } else if ui.down(b, &action) {
            down = Some(i);
        }
        if (maximize || i != 1) && ui.hit(b, action, hint) {
            hovered = Some(i);
        }
    }
    kit::window_buttons(ui.c, ui.t, x0, y, hovered, down);
    if !maximize {
        let b = Rect::new(x0 + 19.5 + 2.0, y + 5.0, 13.0, 13.0);
        ui.c.fill_rect(b, ui.t.window_title.with_alpha(150));
    }
}

/// A window's own close ✕ in its title bar: the hit on `hit`, then the hover / pressed back of every title bar button
/// on `back` (`kit::title_button_back`), under the glyph the caller draws. Whether the mouse is over it.
pub fn close_button(
    ui: &mut Ui,
    hit: Rect,
    back: Rect,
    action: Action,
    hint: &'static str,
) -> bool {
    let down = ui.down(hit, &action);
    let hov = ui.hit(hit, action, hint);
    kit::title_button_back(ui.c, ui.t, back, true, hov, down);
    hov || down
}

/// Window frame with a title bar (§5); the bar drags the window. `buttons` = draw the window
/// buttons at the right (the Mixer draws its own over the slot panel). Returns the client rect.
pub fn window_frame(
    ui: &mut Ui,
    s: &State,
    win: Win,
    r: Rect,
    title: &str,
    title_x: f32,
    buttons: bool,
) -> Rect {
    window_frame_ex(ui, s, win, r, (title, title_x), buttons, false)
}

/// `window_frame` with `flat`: a flat title bar without the separator (inside a floating frame).
pub fn window_frame_ex(
    ui: &mut Ui,
    s: &State,
    win: Win,
    r: Rect,
    (title, title_x): (&str, f32),
    buttons: bool,
    flat: bool,
) -> Rect {
    let t = ui.t;
    ui.c.fill_rect(r, t.window_title);
    let bar = Rect::new(r.x, r.y, r.w, 23.0);
    if !flat {
        ui.c.fill_rect_gradient(
            bar,
            t.window_title.shade(0.04),
            t.window_title.shade(-0.03),
            0.0,
        );
        ui.c.fill_rect(Rect::new(r.x, r.y + 22.0, r.w, 1.0), t.splitter_dark);
    }
    // The title stops short of the window buttons (a narrow window cuts it).
    ui.c.text_clip(
        ui::Font::new(17),
        r.x + title_x,
        r.y + 1.0,
        (title_room(r, buttons) - title_x).max(0.0),
        t.text,
        title,
    );
    ui.hit(bar, Action::WinDrag(win), "Drag to move");
    // Minimize / maximize / close glyphs at the right (1862, 1881, 1901 at full width).
    if buttons {
        window_buttons(
            ui,
            s,
            win,
            r.right() - 64.0,
            r.y,
            t.text_dim.mix(t.glyph, 0.6),
            t.glyph,
        );
    }
    Rect::new(r.x, r.y + 23.0, r.w, r.h - 23.0)
}

/// How far from a title bar's left (at `r`) its text may reach: short of the window buttons when there are any.
pub fn title_room(r: Rect, buttons: bool) -> f32 {
    if buttons { r.w - 68.0 } else { r.w }
}

/// Floating window frame (spec ui/piano-roll.md §1a, same for Playlist / Mixer / Piano roll):
/// 1 px dark border, 5 px frame, 1 px inner line around the client, flat 28 px title bar.
/// Returns the inner rect (laid out like the docked window) when `win` floats, else `None`.
pub fn float_frame(ui: &mut Ui, s: &State, win: Win, r: Rect) -> Option<Rect> {
    if s.dock_manages(win) {
        return None;
    }
    let ws = &s.wins[win.slot()?];
    if ws.maxed || ws.mini || r.h < 2.0 * crate::app::TITLE_H {
        return None;
    }
    let t = ui.t;
    let inner = Rect::new(r.x + 7.0, r.y + 5.0, r.w - 14.0, r.h - 12.0);
    ui.c.fill_rect(r, ui.t.s(0x191d1f));
    ui.c.fill_rect(r.inset(1.0), t.window_title);
    ui.c.fill_rect(
        Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, 1.0),
        ui.t.s(0x303436),
    );
    ui.c.fill_rect(
        Rect::new(inner.x - 1.0, inner.y + 22.0, inner.w + 2.0, inner.h - 21.0),
        ui.t.s(0x131718),
    );
    ui.hit(
        Rect::new(r.x, r.y, r.w, 28.0),
        Action::WinDrag(win),
        "Drag to move",
    );
    Some(inner)
}

/// The (layout rect, client rect) that `framed` returns for `win` at `r`, without painting.
pub fn frame_rects(s: &State, win: Win, r: Rect) -> (Rect, Rect) {
    let floats = !s.dock_manages(win)
        && win
            .slot()
            .is_some_and(|i| !s.wins[i].maxed && !s.wins[i].mini)
        && r.h >= 2.0 * crate::app::TITLE_H;
    let r = if floats {
        Rect::new(r.x + 7.0, r.y + 5.0, r.w - 14.0, r.h - 12.0)
    } else {
        r
    };
    (r, Rect::new(r.x, r.y + 23.0, r.w, r.h - 23.0))
}

/// Window frame for `win`: the floating frame when it floats, else the docked title bar.
/// Returns (layout rect, client rect).
pub fn framed(
    ui: &mut Ui,
    s: &State,
    win: Win,
    r: Rect,
    title: &str,
    title_x: f32,
    buttons: bool,
) -> (Rect, Rect) {
    match float_frame(ui, s, win, r) {
        Some(inner) => (
            inner,
            window_frame_ex(ui, s, win, inner, (title, title_x), buttons, true),
        ),
        None => (r, window_frame(ui, s, win, r, title, title_x, buttons)),
    }
}
