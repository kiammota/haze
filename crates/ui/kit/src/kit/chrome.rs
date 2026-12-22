// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Window chrome, title bars, floating frames, popups, and tooltips.

use theme::{Color, Palette};

use crate::{Canvas, Font, Rect};
use super::METRICS;

// ---------------------------------------------------------------- windows and popups

/// Title bar of a docked / framed window: gradient bar, separator, title text. Returns the client top y.
pub fn title_bar(c: &mut Canvas, t: &Palette, r: Rect, title: &str, title_x: f32, flat: bool) -> f32 {
    let h = METRICS.title_h;
    let bar = Rect::new(r.x, r.y, r.w, h);
    if !flat {
        c.fill_rect_gradient(bar, t.window_title.shade(0.04), t.window_title.shade(-0.03), 0.0);
        c.fill_rect(Rect::new(r.x, r.y + h - 1.0, r.w, 1.0), t.splitter_dark);
    }
    c.text(Font::new(17), r.x + title_x, r.y + 1.0, t.text, title);
    r.y + h
}

/// Floating window frame: 1 px border, 5 px frame, inner line around the client. Returns the inner rect.
pub fn float_frame(c: &mut Canvas, t: &Palette, r: Rect) -> Rect {
    if t.style.borderless {
        c.fill_rect(r, t.window_title);
        return Rect::new(r.x + 7.0, r.y + 5.0, r.w - 14.0, r.h - 12.0);
    }
    c.fill_rect(r, t.window_border);
    c.fill_rect(r.inset(1.0), t.window_title);
    c.fill_rect(Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, 1.0), t.window_title_hi.shade(0.04));
    let inner = Rect::new(r.x + 7.0, r.y + 5.0, r.w - 14.0, r.h - 12.0);
    c.fill_rect(Rect::new(inner.x - 1.0, inner.y + 22.0, inner.w + 2.0, inner.h - 21.0), t.s(0x131718));
    inner
}

/// Dropdown / popup panel body with a soft shadow.
pub fn popup(c: &mut Canvas, t: &Palette, r: Rect) {
    c.fill_rrect(r.outset(3.0), 6.0, Color::rgb(0).with_alpha(40));
    c.fill_rrect(r.outset(1.5), 4.0, Color::rgb(0).with_alpha(70));
    if t.style.borderless {
        c.fill_rect(r, t.menu_pop);
    } else {
        c.fill_rect(r, t.s(0x4d545a));
        c.fill_rect(r.inset(1.0), t.menu_pop);
    }
}

/// Hovered row of a list or menu.
pub fn row_highlight(c: &mut Canvas, t: &Palette, r: Rect) {
    c.fill_rect(r, t.menu_pop_hi);
}

/// Tooltip bubble: dark, rounded, name line and optional caption line. `at` = top-left; kept inside `bounds`.
pub fn tooltip(c: &mut Canvas, t: &Palette, at: (f32, f32), name: &str, caption: &str, bounds: Rect) -> Rect {
    let (nf, cf) = (Font::new(17), Font::new(14));
    let w =
        (c.text_width(nf, name).max(if caption.is_empty() { 0.0 } else { c.text_width(cf, caption) }) + 18.0).round();
    let h = if caption.is_empty() { 26.0 } else { 46.0 };
    let x = at.0.min(bounds.right() - w - 4.0).max(bounds.x + 4.0);
    let y = if at.1 + h > bounds.bottom() { at.1 - h - 24.0 } else { at.1 };
    let b = Rect::new(x, y, w, h);
    c.fill_rrect(b.outset(1.0), 7.0, Color::rgb(0).with_alpha(90));
    c.fill_rrect(b, 6.0, t.s(0x090909).with_alpha(245));
    c.text(nf, b.x + 9.0, b.y + 3.0, t.tx(0xffffff), name);
    if !caption.is_empty() {
        c.text(cf, b.x + 9.0, b.y + 24.0, t.text_dim, caption);
    }
    b
}

/// The back of a title bar button (minimize / maximize / close, or a window's own close ✕) under its glyph: a rounded
/// fill while the mouse is over it (red for `close`), darker while it is held down; nothing otherwise.
pub fn title_button_back(c: &mut Canvas, t: &Palette, b: Rect, close: bool, hover: bool, down: bool) {
    if !hover && !down {
        return;
    }
    c.fill_rrect(b, 3.0, if close { t.record.with_alpha(170) } else { t.button_hi });
    if down {
        c.fill_rrect(b, 3.0, Color::rgb(0).with_alpha(70));
    }
}

/// Minimize / maximize / close glyphs (drawn with Tabler icons) in a row from `x0`; `hovered` = index under the mouse,
/// `down` = index held down with the mouse still over it.
pub fn window_buttons(
    c: &mut Canvas,
    t: &Palette,
    x0: f32,
    y: f32,
    hovered: Option<usize>,
    down: Option<usize>,
) -> [Rect; 3] {
    use crate::tabler as tb;
    let mut out = [Rect::default(); 3];
    for (i, icon) in [&tb::MINUS, &tb::SQUARES, &tb::X].into_iter().enumerate() {
        let b = Rect::new(x0 + i as f32 * 19.5, y + 3.0, 17.0, 17.0);
        let hov = hovered == Some(i) || down == Some(i);
        title_button_back(c, t, b, i == 2, hov, down == Some(i));
        c.icon(icon, b.inset(2.0), if hov { t.tx(0xffffff) } else { t.text_dim.mix(t.glyph, 0.6) });
        out[i] = b;
    }
    out
}
