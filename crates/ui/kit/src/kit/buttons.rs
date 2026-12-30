// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared button, surface, arrow, and direction primitives.

use theme::{Color, Palette};

use crate::{tabler, Canvas, Glyph, Rect};
use super::{face, high_visibility, ink, scroll_arrow, State};

// ---------------------------------------------------------------- surfaces

/// Raised panel: soft vertical gradient, lighter at the top.
pub fn raised(c: &mut Canvas, r: Rect, base: Color, radius: f32) {
    c.fill_rect_gradient(r, base.shade(0.045), base.shade(-0.035), radius);
}

/// `raised` in the palette's design.
pub fn raised_in(c: &mut Canvas, _t: &Palette, r: Rect, base: Color, radius: f32) {
    raised(c, r, base, radius);
}

/// Sunken panel (hint bar, monitors, value displays): flat fill inside a 1 px dark border.
pub fn sunken(c: &mut Canvas, t: &Palette, r: Rect, fill: Color) {
    if t.style.borderless {
        c.fill_rect(r, fill);
        return;
    }
    c.fill_rect(r, t.toolbar_edge);
    c.fill_rect(r.inset(1.0), fill);
}

/// A 1 px outline with a fill (rounded).
pub fn bordered(c: &mut Canvas, r: Rect, radius: f32, border: Color, fill: Color) {
    c.fill_rrect(r, radius, border);
    c.fill_rrect(r.inset(1.0), (radius - 0.5).max(0.0), fill);
}

/// Dotted vertical separator (four 2x2 dots).
pub fn grip(c: &mut Canvas, t: &Palette, x: f32, y: f32) {
    for k in 0..4 {
        c.fill_rect(Rect::new(x, y + 4.0 * k as f32, 2.0, 2.0), t.s(0x4c4b47));
    }
}

// ---------------------------------------------------------------- buttons

/// The FL-style raised button face (spec §1): 1 px border with softened corners, an elliptical radial face
/// (light centre, darker edges) and a darker 1 px inner rim. `on`/pressed light it orange (Highlight role).
pub fn button(c: &mut Canvas, t: &Palette, r: Rect, st: State) {
    let bg = t.toolbar;
    let lit = st.on || st.pressed;
    if st.disabled && !lit {
        if t.style.borderless {
            c.fill_rect(r.inset(1.0), bg.shade(-0.03));
        } else {
            // Not available: no raised face, just a faint outline on the background.
            c.fill_rect(r, bg.mix(t.splitter_dark, 0.45));
            c.fill_rect(r.inset(1.0), bg.shade(-0.03));
        }
        return;
    }
    let (border, center, edge) = if st.on {
        (t.on_bottom.shade(-0.3), t.on_top, t.on_bottom)
    } else if st.pressed {
        (
            t.on_bottom.shade(-0.3),
            t.on_top.mix(t.on_bottom, 0.2),
            t.on_bottom,
        )
    } else if st.hover {
        (t.splitter_dark, t.button_hi.mix(t.text, 0.04), t.button)
    } else {
        (t.splitter_dark, t.button_hi.mix(t.button, 0.4), t.button)
    };
    if t.style.borderless && !lit && !st.hover {
        c.fill_rrect(r.inset(1.0), 2.0, center.mix(edge, 0.5));
        return;
    }
    c.fill_rect(r, border);
    for (x, y) in [
        (r.x, r.y),
        (r.right() - 1.0, r.y),
        (r.x, r.bottom() - 1.0),
        (r.right() - 1.0, r.bottom() - 1.0),
    ] {
        c.pixel(x, y, bg.mix(border, 0.25));
    }
    let f = r.inset(1.0);
    c.fill_radial(f, center, edge);
    let rim = t.splitter_dark.with_alpha(if lit { 26 } else { 40 });
    c.fill_rect(Rect::new(f.x, f.y, f.w, 1.0), rim);
    c.fill_rect(Rect::new(f.x, f.bottom() - 1.0, f.w, 1.0), rim);
    c.fill_rect(Rect::new(f.x, f.y + 1.0, 1.0, f.h - 2.0), rim);
    c.fill_rect(Rect::new(f.right() - 1.0, f.y + 1.0, 1.0, f.h - 2.0), rim);
}

/// A button with an icon (glyph drawn by the caller-supplied painter so app and plugin icon sets both work).
pub fn icon_button(
    c: &mut Canvas,
    t: &Palette,
    r: Rect,
    st: State,
    icon: &crate::tabler::TablerIcon,
    pad: f32,
) {
    button(c, t, r, st);
    c.icon(icon, r.inset(pad), ink(t, st));
}

/// Flat bevelled push button (small square buttons: scroll arrows, spin buttons).
pub fn flat_button(c: &mut Canvas, t: &Palette, r: Rect, st: State) {
    c.fill_rect(r, t.s(0x131618));
    let (a, b) = (face(t.s(0x36383a), st), face(t.s(0x2c2e30), st));
    c.fill_rect_gradient(r.inset(1.0), a, b, 0.0);
}

/// Arrow glyph direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// The original geometry of a right-pointing menu indicator.
#[derive(Debug, Clone, Copy)]
pub enum MenuIndicator {
    Triangle {
        half_width: f32,
        half_height: f32,
    },
    Chevron {
        half_width: f32,
        half_height: f32,
        stroke: f32,
    },
}

impl MenuIndicator {
    pub fn triangle(size: f32) -> Self {
        Self::Triangle {
            half_width: size * 0.55,
            half_height: size,
        }
    }

    pub fn chevron(size: f32) -> Self {
        Self::Chevron {
            half_width: size * 0.55,
            half_height: size,
            stroke: 1.2,
        }
    }
}

/// Draws the shared right-caret asset, rotated about the centre of its box.
pub fn menu_caret(c: &mut Canvas, bounds: Rect, angle: f32, color: Color) {
    c.rotated_icon(&tabler::CARET_RIGHT, bounds, color, angle);
}

/// Turns a right-pointing menu indicator clockwise around its centre.
pub fn menu_indicator(
    c: &mut Canvas,
    x: f32,
    y: f32,
    shape: MenuIndicator,
    angle: f32,
    color: Color,
) {
    let (sin, cos) = angle.sin_cos();
    let at = |dx: f32, dy: f32| (x + dx * cos - dy * sin, y + dx * sin + dy * cos);
    match shape {
        MenuIndicator::Triangle {
            half_width,
            half_height,
        } => {
            let mut g = Glyph::new();
            g.polygon(&[
                at(-half_width, -half_height),
                at(half_width, 0.0),
                at(-half_width, half_height),
            ]);
            c.glyph(color, &g);
        }
        MenuIndicator::Chevron {
            half_width,
            half_height,
            stroke,
        } => {
            c.polyline(
                &[
                    at(-half_width, -half_height),
                    at(half_width, 0.0),
                    at(-half_width, half_height),
                ],
                stroke,
                color,
            );
        }
    }
}

/// Open chevron (stroke) centred at (cx, cy), `size` = half height.
pub fn chevron(c: &mut Canvas, cx: f32, cy: f32, size: f32, dir: Dir, col: Color) {
    let (s, h) = (size, size * 0.55);
    let pts = match dir {
        Dir::Left => [(cx + h, cy - s), (cx - h, cy), (cx + h, cy + s)],
        Dir::Right => [(cx - h, cy - s), (cx + h, cy), (cx - h, cy + s)],
        Dir::Up => [(cx - s, cy + h), (cx, cy - h), (cx + s, cy + h)],
        Dir::Down => [(cx - s, cy - h), (cx, cy + h), (cx + s, cy - h)],
    };
    c.polyline(&pts, 1.2, col);
}

/// Solid triangle (menu arrows, combo arrows) centred at (cx, cy).
pub fn triangle(c: &mut Canvas, cx: f32, cy: f32, size: f32, dir: Dir, col: Color) {
    let (s, h) = (size, size * 0.55);
    let pts = match dir {
        Dir::Left => [(cx + h, cy - s), (cx - h, cy), (cx + h, cy + s)],
        Dir::Right => [(cx - h, cy - s), (cx + h, cy), (cx - h, cy + s)],
        Dir::Up => [(cx - s, cy + h), (cx, cy - h), (cx + s, cy + h)],
        Dir::Down => [(cx - s, cy - h), (cx, cy + h), (cx + s, cy - h)],
    };
    let mut g = Glyph::new();
    g.polygon(&pts);
    c.glyph(col, &g);
}

/// Scroll-bar end / stepper button with an arrow.
pub fn arrow_button(c: &mut Canvas, t: &Palette, r: Rect, dir: Dir, st: State) {
    flat_button(c, t, r, st);
    let col = if st.hover {
        t.glyph
    } else {
        t.glyph.with_alpha(150)
    };
    chevron(c, r.cx().round(), r.cy().round(), 5.0, dir, col);
}

/// A scroll bar's end button: `arrow_button`, with the light arrow of high visibility while it is on
/// (`scroll_arrow`).
pub fn scroll_arrow_button(c: &mut Canvas, t: &Palette, r: Rect, dir: Dir, st: State) {
    let Some(col) = scroll_arrow(t, st, high_visibility()) else {
        return arrow_button(c, t, r, dir, st);
    };
    flat_button(c, t, r, st);
    chevron(c, r.cx().round(), r.cy().round(), 5.0, dir, col);
}

/// Small up/down spin mark next to a number.
pub fn spin_mark(c: &mut Canvas, x: f32, cy: f32, col: Color) {
    c.polyline(
        &[
            (x - 1.5, cy - 6.0),
            (x + 1.0, cy - 4.0),
            (x - 1.5, cy - 2.0),
        ],
        1.0,
        col,
    );
    c.polyline(
        &[
            (x + 1.0, cy + 2.0),
            (x - 1.5, cy + 4.0),
            (x + 1.0, cy + 6.0),
        ],
        1.0,
        col,
    );
}

/// Canonical shared "+" add-button asset used across the toolbar, playlist, channel rack,
/// mixer, and container views.
///
/// - Idle: crisp understated "+" glyph matching the active theme.
/// - Hover: soft theme-accent highlight fill, 1 px highlight rim, and lit "+" glyph.
/// - Pressed: luminous radial light burst ("click flash") with a bright theme-accent core.
pub fn plus_button(c: &mut Canvas, t: &Palette, r: Rect, st: State, hover_t: f32) {
    let ht = if st.disabled {
        0.0
    } else {
        hover_t.clamp(0.0, 1.0)
    };
    let box_r = r.inset(0.5);
    let rad = 3.0_f32.min(box_r.w * 0.3).min(box_r.h * 0.3).max(0.0);
    let accent = t.pill;
    let bright = t.on_top;
    let core_flash = t.text.mix(t.on_top, 0.5);

    let (cx, cy) = (r.cx().round(), r.cy().round());
    let arm = ((r.w.min(r.h) * 0.27).clamp(3.5, 5.0)).round();
    let thick = if arm >= 5.0 { 2.0 } else { 1.6 };
    let half = thick * 0.5;

    if !st.disabled && box_r.w > 1.0 && box_r.h > 1.0 {
        if st.pressed {
            // Subtle luminous click light strictly clipped inside the rounded border so it never hides the "+".
            c.fill_rrect(box_r, rad, accent.with_alpha(56));
            let inner = box_r.inset(1.0);
            if inner.w > 1.0 && inner.h > 1.0 {
                c.fill_rrect(inner, (rad - 1.0).max(0.0), bright.with_alpha(30));
            }
            c.stroke_rrect(box_r, rad, 1.0, bright.with_alpha(215));
        } else if ht > 0.005 {
            // Smoothly animated theme-accent hover highlight strictly respecting rounded corners.
            let fill_a = (ht * 34.0).round().clamp(0.0, 255.0) as u8;
            let rim_a = (ht * 155.0).round().clamp(0.0, 255.0) as u8;
            if fill_a > 0 {
                c.fill_rrect(box_r, rad, accent.with_alpha(fill_a));
            }
            if rim_a > 0 {
                c.stroke_rrect(box_r, rad, 1.0, accent.with_alpha(rim_a));
            }
        }
    }

    let idle_ink = t.glyph.with_alpha(205);
    let hover_ink = bright.mix(accent, 0.2);
    let ink = if st.disabled {
        t.text_faint
    } else if st.pressed {
        core_flash
    } else if ht > 0.005 {
        idle_ink.mix(hover_ink, ht)
    } else {
        idle_ink
    };

    c.fill_rrect(Rect::new(cx - arm, cy - half, arm * 2.0, thick), half, ink);
    c.fill_rrect(Rect::new(cx - half, cy - arm, thick, arm * 2.0), half, ink);
}
