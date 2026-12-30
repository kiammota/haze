// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Widget looks for stock plugin editors ("Pith": outlined grey panels, dark wells, lemon for what is on).

use std::f32::consts::PI;

use theme::design::lemon as brand;
use theme::Color;

use super::State;
use crate::{Canvas, Font, Rect};

/// Hairline over a surface: a step toward the dark highlight.
pub fn hairline(base: Color) -> Color {
    base.mix(brand::DARK_HIGHLIGHT.with_alpha(base.a), 0.45)
}

/// A neutral face for a pointer state.
pub fn face(base: Color, st: State) -> Color {
    if st.pressed {
        base.shade(-0.06)
    } else if st.hover {
        base.mix(brand::DARK_HIGHLIGHT, 0.35)
    } else {
        base
    }
}

/// Text / glyph colour on a lemon face (the plugin editors' brand look).
pub fn ink_on_lemon() -> Color {
    brand::COLORED_DARK
}

/// Text colour that reads on `col` (dark on light faces, light on dark ones).
pub fn ink_on(col: Color) -> Color {
    if col.hsl().2 > 0.62 {
        brand::COLORED_DARK
    } else {
        Color::rgb(0xf4f4f4)
    }
}

/// Lit (lemon) face: a soft top-light gradient from the highlight to the main colour (the plugin editors' brand look).
pub fn lit(c: &mut Canvas, r: Rect, radius: f32, hover: bool) {
    let (top, bottom) = if hover {
        (brand::HIGHLIGHT, brand::MAIN.mix(brand::HIGHLIGHT, 0.35))
    } else {
        (brand::HIGHLIGHT.mix(brand::MAIN, 0.45), brand::MAIN)
    };
    c.fill_rect_gradient(r, top, bottom, radius);
}

/// A rounded panel with a 1 px outline.
pub fn outlined(c: &mut Canvas, r: Rect, radius: f32, line: Color, fill: Color) {
    c.fill_rrect(r, radius, line);
    c.fill_rrect(r.inset(1.0), (radius - 1.0).max(0.0), fill);
}

// ---------------------------------------------------------------- plugin editors

/// Colours of Haze's own plugin editors in the Lemon design ("Pith": outlined grey panels, dark wells, lemon
/// for what is on). The Lemon palette is fixed, so these are plain colours.
pub mod plug {
    use theme::Color;

    /// Editor background.
    pub const BG: Color = Color::rgb(0x2b2b2b);
    /// Panels and cards: outline and fill.
    pub const PANEL_LINE: Color = Color::rgb(0x232323);
    pub const PANEL: Color = Color::rgb(0x333333);
    /// Display wells (graphs, the waveform, fader slots): outline and fill.
    pub const WELL_LINE: Color = Color::rgb(0x181818);
    pub const WELL: Color = Color::rgb(0x1f1f1f);
    /// Fields (lists, button groups): outline and fill.
    pub const FIELD_LINE: Color = Color::rgb(0x1c1c1c);
    pub const FIELD: Color = Color::rgb(0x262626);
    /// Raised button face and its outline.
    pub const FACE: Color = Color::rgb(0x464646);
    pub const FACE_LINE: Color = Color::rgb(0x232323);
    /// Knob track ring.
    pub const TRACK: Color = Color::rgb(0x1d1d1d);
    /// Grid lines in wells, marks and ticks.
    pub const GRID: Color = Color::rgb(0x262626);
    pub const TICK: Color = Color::rgb(0x4a4a4a);
    /// Secondary text (captions, glyphs) and disabled text.
    pub const DIM: Color = Color::rgb(0xa3a3a3);
    pub const FAINT: Color = Color::rgb(0x7f7f7f);
    /// Captions and glyphs of controls that are greyed out (not available yet).
    pub const OFF: Color = Color::rgb(0x5f5f5f);
    /// The large plugin name in wordmarks.
    pub const WORDMARK: Color = Color::rgb(0x6b6b6b);
    /// Page strip (standalone editors): background and its bottom line.
    pub const STRIP: Color = Color::rgb(0x252525);
    pub const STRIP_LINE: Color = Color::rgb(0x1c1c1c);
}

/// Plugin knob: a full track ring, the value as an arc in `arc` over 270° (from the centre when `bipolar`), a dark disc
/// and a light pointer. `r` = outer radius, `w` = ring width. Disabled: no arc, a faint pointer.
#[allow(clippy::too_many_arguments)]
pub fn dial(
    c: &mut Canvas,
    cx: f32,
    cy: f32,
    r: f32,
    w: f32,
    value: f32,
    bipolar: bool,
    arc: Color,
    st: State,
) {
    let v = value.clamp(0.0, 1.0);
    let (start, sweep) = (0.75 * PI, 1.5 * PI);
    let a = start + sweep * v;
    let ring = r - w / 2.0;
    c.arc(cx, cy, ring, start, sweep, w, plug::TRACK);
    let a0 = if bipolar { start + sweep / 2.0 } else { start };
    if !st.disabled && (a - a0).abs() > 0.01 {
        let col = if st.hover || st.pressed {
            arc.mix(Color::rgb(0xffffff), 0.2)
        } else {
            arc
        };
        c.arc(cx, cy, ring, a0.min(a), (a - a0).abs(), w, col);
    }
    let disc = r - w - 1.5;
    dial_disc(c, cx, cy, disc, st);
    let pc = if st.disabled {
        plug::FAINT
    } else {
        Color::rgb(0xe6e6e6)
    };
    let (p0, p1) = (disc * 0.25, (disc - 1.5).max(1.0));
    c.line(
        cx + p0 * a.cos(),
        cy + p0 * a.sin(),
        cx + p1 * a.cos(),
        cy + p1 * a.sin(),
        (disc * 0.22).clamp(1.4, 2.2),
        pc,
    );
}

/// The dark disc of a plugin knob (lighter on hover).
pub fn dial_disc(c: &mut Canvas, cx: f32, cy: f32, disc: f32, st: State) {
    let (top, bottom) = if (st.hover || st.pressed) && !st.disabled {
        (0x5c5c5c, 0x404040)
    } else {
        (0x525252, 0x383838)
    };
    c.fill_rect_gradient(
        Rect::new(cx - disc, cy - disc, 2.0 * disc, 2.0 * disc),
        Color::rgb(top),
        Color::rgb(bottom),
        disc,
    );
}

/// Toggle in place of a round radio (same centre): a 12 px rounded square, lemon when on. Disabled options are an
/// outline, with a dim inner square when on (they still toggle).
pub fn toggle(c: &mut Canvas, cx: f32, cy: f32, on: bool, st: State) {
    let r = Rect::new(cx - 6.0, cy - 6.0, 12.0, 12.0);
    if st.disabled {
        c.stroke_rrect(
            r.inset(0.5),
            3.5,
            1.0,
            if st.hover {
                Color::rgb(0x5f5f5f)
            } else {
                Color::rgb(0x4f4f4f)
            },
        );
        if on {
            c.fill_rrect(r.inset(3.0), 2.0, Color::rgb(0x6e6436));
        }
        return;
    }
    if on {
        c.fill_rrect(r, 4.0, brand::DEEP);
        let (top, bottom) = if st.hover {
            (
                Color::rgb(0xffffff).mix(brand::HIGHLIGHT, 0.5),
                brand::HIGHLIGHT.mix(brand::MAIN, 0.5),
            )
        } else {
            (brand::HIGHLIGHT, brand::MAIN)
        };
        c.fill_rect_gradient(r.inset(1.0), top, bottom, 3.0);
    } else {
        c.fill_rrect(
            r,
            4.0,
            if st.hover {
                Color::rgb(0x111111)
            } else {
                plug::FIELD_LINE
            },
        );
        c.fill_rrect(
            r.inset(1.0),
            3.0,
            if st.hover {
                Color::rgb(0x363636)
            } else {
                Color::rgb(0x2a2a2a)
            },
        );
    }
}

/// Panel or card: outlined, radius 10.
pub fn plug_panel(c: &mut Canvas, r: Rect) {
    outlined(c, r, 10.0, plug::PANEL_LINE, plug::PANEL);
}

/// Greys out a panel (`plug_panel`) whose controls do nothing yet: the editor background over it, at the strength of
/// the app's veil over controls that are not available.
pub fn plug_veil(c: &mut Canvas, r: Rect) {
    c.fill_rrect(r, 10.0, plug::BG.with_alpha(155));
}

/// Display well (graphs, waveform), radius `radius`.
pub fn plug_well(c: &mut Canvas, r: Rect, radius: f32) {
    outlined(c, r, radius, plug::WELL_LINE, plug::WELL);
}

/// Field (list box, button group): outlined dark rounded box; hover lifts it, pressed darkens it.
pub fn field(c: &mut Canvas, r: Rect, st: State) {
    let fill = if st.pressed {
        Color::rgb(0x1f1f1f)
    } else if st.hover {
        Color::rgb(0x2f2f2f)
    } else {
        plug::FIELD
    };
    outlined(c, r, 6.0_f32.min(r.h / 2.0), plug::FIELD_LINE, fill);
}

/// Raised button (rounded square, radius `radius`): grey face with a dark outline, lit lemon when `st.on`; disabled,
/// only an outline (olive when on, as a disabled `toggle`). Returns the colour for its label or glyph.
pub fn plug_button(c: &mut Canvas, r: Rect, radius: f32, st: State) -> Color {
    if st.disabled {
        c.stroke_rrect(
            r.inset(0.5),
            (radius - 0.5).max(0.0),
            1.0,
            if st.on {
                Color::rgb(0x6e6436)
            } else {
                plug::FACE
            },
        );
        return plug::OFF;
    }
    if st.on {
        c.fill_rrect(r, radius, brand::DEEP);
        lit(c, r.inset(1.0), (radius - 1.0).max(0.0), st.hover);
        return brand::COLORED_DARK;
    }
    let fill = if st.pressed {
        Color::rgb(0x3a3a3a)
    } else if st.hover {
        Color::rgb(0x525252)
    } else {
        plug::FACE
    };
    outlined(c, r, radius, plug::FACE_LINE, fill);
    if st.hover {
        Color::rgb(0xffffff)
    } else {
        brand::TEXT
    }
}

/// Text drawn letter by letter with `track` px between letters, left edge at `x`, top at `y`; returns its width.
pub fn spaced(c: &mut Canvas, f: Font, x: f32, y: f32, col: Color, s: &str, track: f32) -> f32 {
    let mut cx = x;
    for (i, ch) in s.chars().enumerate() {
        if i > 0 {
            cx += track;
        }
        let mut b = [0; 4];
        let g = ch.encode_utf8(&mut b);
        c.text(f, cx.round(), y, col, g);
        cx += c.text_width(f, g);
    }
    cx - x
}

/// Width of [`spaced`] text.
pub fn spaced_width(c: &mut Canvas, f: Font, s: &str, track: f32) -> f32 {
    let n = s.chars().count();
    s.chars()
        .map(|ch| c.text_width(f, ch.encode_utf8(&mut [0; 4])))
        .sum::<f32>()
        + track * n.saturating_sub(1) as f32
}

/// The small lemon drawn next to plugin wordmarks: a tilted oval with a nub at each end, `s` = half its length.
pub fn lemon_mark(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Color) {
    let (sin, cos) = (-0.5f32).sin_cos();
    let at = |x: f32, y: f32| (cx + x * cos - y * sin, cy + x * sin + y * cos);
    let oval = |ox: f32, rx: f32, ry: f32| -> Vec<(f32, f32)> {
        (0..24)
            .map(|i| {
                let a = i as f32 / 24.0 * 2.0 * PI;
                at(ox + rx * a.cos(), ry * a.sin())
            })
            .collect()
    };
    c.fill_polygon(&oval(0.0, s, s * 0.72), col);
    c.fill_polygon(&oval(s * 1.02, s * 0.18, s * 0.14), col);
    c.fill_polygon(&oval(-s * 1.02, s * 0.18, s * 0.14), col);
}

/// A plugin wordmark: the lemon mark and "LEMON" small in lemon above `name` large and grey, right-aligned at
/// `right` (or left-aligned at `right` when `left`). `top` = top of the small line.
pub fn wordmark(c: &mut Canvas, x: f32, top: f32, left: bool, name: &str, big: Font, small: Font) {
    let (wn, ws) = (
        spaced_width(c, big, name, 3.0),
        spaced_width(c, small, "LEMON", 3.0),
    );
    let lh_s = c.line_height(small);
    let x0 = if left { x } else { x - wn };
    let sx = if left {
        x0 + 12.0
    } else {
        (x - ws).max(x0 + 12.0)
    };
    lemon_mark(c, sx - 8.0, top + lh_s / 2.0, 4.5, brand::MAIN);
    spaced(c, small, sx, top, brand::MAIN, "LEMON", 3.0);
    spaced(c, big, x0, top + lh_s - 2.0, plug::WORDMARK, name, 3.0);
}

/// A text tab of a set (envelope targets), `x` = the text's left edge: the chosen one is a dark rounded pill with its
/// name in `col`.
#[allow(clippy::too_many_arguments)]
pub fn text_tab(
    c: &mut Canvas,
    cell: Rect,
    x: f32,
    name: &str,
    font: Font,
    col: Color,
    active: bool,
    st: State,
) {
    let pill = Rect::new(cell.x, cell.y + 4.0, cell.w, cell.h - 8.0);
    if active {
        outlined(c, pill, 7.0, plug::FIELD_LINE, plug::FIELD);
    } else if st.hover {
        c.fill_rrect(pill, 7.0, Color::rgb(0x333333));
    }
    let ink = if active {
        col
    } else if st.hover {
        brand::TEXT
    } else {
        plug::DIM
    };
    let lh = c.line_height(font);
    c.text(font, x, (cell.cy() - lh / 2.0).round(), ink, name);
}

/// A small button of a set (LFO shapes): the chosen one on a dark rounded square. Returns its glyph colour (`col`
/// when chosen, `plug::OFF` when disabled).
pub fn choice_button(c: &mut Canvas, r: Rect, on: bool, col: Color, st: State) -> Color {
    if st.disabled {
        if on {
            outlined(c, r, 5.0, plug::FIELD_LINE, plug::FIELD);
        }
        return plug::OFF;
    }
    if on {
        outlined(c, r, 5.0, plug::FIELD_LINE, plug::FIELD);
    } else if st.hover {
        c.fill_rrect(r, 5.0, Color::rgb(0x3d3d3d));
    }
    if on {
        col
    } else if st.hover {
        brand::TEXT
    } else {
        plug::DIM
    }
}

/// The page strip of a standalone plugin editor (`r` = the strip row): the chosen page's cell lit lemon. `icon`
/// paints page `i`'s icon centred at (x, y) in the given colour.
#[allow(clippy::too_many_arguments)]
pub fn page_strip(
    c: &mut Canvas,
    r: Rect,
    pages: u8,
    active: u8,
    hover: Option<u8>,
    cell_x: &dyn Fn(u8) -> f32,
    icon: &mut dyn FnMut(&mut Canvas, u8, f32, f32, Color),
) {
    c.fill_rect(r, plug::STRIP);
    c.fill_rect(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), plug::STRIP_LINE);
    for i in 0..pages {
        let x = cell_x(i);
        let cell = Rect::new(x + 4.0, r.y + 5.0, 37.0, r.h - 11.0);
        let on = i == active;
        if on {
            lit(c, cell, 8.0, false);
        } else if hover == Some(i) {
            c.fill_rrect(cell, 8.0, Color::rgb(0x333333));
        }
        let col = if on {
            brand::COLORED_DARK
        } else if hover == Some(i) {
            brand::TEXT
        } else {
            plug::DIM
        };
        icon(c, i, cell.cx(), cell.cy(), col);
    }
}
