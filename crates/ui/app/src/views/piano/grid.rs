// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub(super) fn overview(ui: &mut Ui, s: &State, l: &Layout, g: &Geom, notes: &[Note], ch: Option<u16>) {
    let t = ui.t;
    let o = l.overview;
    // Horizontal scroll bar over the pattern plus room to scroll on (half a screen past the
    // pattern or the current view).
    let view = l.grid.w / g.ppt;
    let len = piano::pattern_length(&s.session, s.pattern()) as f32;
    let span = s.piano.bar_span.unwrap_or(len.max(g.scroll_x + view) + view / 2.0);
    // Scroll arrows at both ends (§1a); the bar runs between them (small scroll bars: no arrows).
    let arrow = if super::super::small_scrollbars() { 0.0 } else { 19.0 };
    if arrow > 0.0 {
        arrow_button(ui, Rect::new(o.x, o.y, arrow, o.h), 0, Scroll::PianoX);
        arrow_button(ui, Rect::new(l.grid.right() - arrow, o.y, arrow, o.h), 1, Scroll::PianoX);
    }
    corner_button(ui, Rect::new(l.vscroll.x, o.y, l.vscroll.w, o.h));
    let track = Rect::new(o.x + arrow, o.y, (l.grid.right() - o.x - 2.0 * arrow).max(0.0), o.h);
    super::super::scrollbar(ui, track, false, g.scroll_x * g.ppt, l.grid.w, span * g.ppt, Scroll::PianoX);
    // Mini-map: one dash per note of the channel.
    let dash = t.note_top.mix(t.note_bottom, 0.5);
    for n in notes.iter().filter(|n| Some(n.channel) == ch) {
        let x = o.x + n.position as f32 / span * o.w;
        let w = (piano::shown_len(&s.session, n) as f32 / span * o.w).max(1.0);
        let y = o.y + 3.0 + (1.0 - f32::from(n.key) / TOP_KEY as f32) * (o.h - 7.0);
        ui.c.fill_rect(Rect::new(x, y.round(), w, 1.0), dash);
    }
}

pub(super) fn ruler(
    ui: &mut Ui,
    l: &Layout,
    g: &Geom,
    range: Option<(f32, f32)>,
    marker: u32,
    markers: &[(u32, String)],
) {
    let t = ui.t;
    ui.hit(
        Rect::new(l.grid.x, l.ruler.y, l.grid.w, l.ruler.h),
        Action::PianoRuler,
        "Drag: move the play start - right-drag: select a time range",
    );
    // The content keeps to the bottom 19 px; small scroll bars make the ruler taller, the extra band plain.
    ui.c.fill_rect(Rect::new(l.ruler.x, l.ruler.y, l.ruler.w, l.ruler.h - 19.0), t.ruler);
    let rr = Rect::new(l.ruler.x, l.ruler.bottom() - 19.0, l.ruler.w, 19.0);
    ui.c.fill_rect(Rect::new(rr.x, rr.y, rr.w, 17.0), t.ruler);
    ui.c.fill_rect(Rect::new(rr.x, rr.y + 17.0, rr.w, 1.0), ui.t.s(0x16191c));
    ui.c.fill_rect(Rect::new(rr.x, rr.y + 18.0, rr.w, 1.0), ui.t.s(0x090c0f));
    ui.c.push_clip(Rect::new(l.grid.x, rr.y, l.grid.w, rr.h));
    // Time selection: red band (§10, colours sampled from FL).
    if let Some((x0, x1)) = range {
        let b = Rect::span(x0, x1, rr.y + 1.0, rr.y + 19.0);
        ui.c.fill_rect_gradient(b, Color::rgb(0x9c5353), Color::rgb(0x944a4b), 0.0);
        ui.c.fill_rect(Rect::new(b.x, b.y, b.w, 1.0), Color::rgb(0xbf7576));
        ui.c.fill_rect(Rect::new(b.x, b.bottom() - 2.0, b.w, 1.0), Color::rgb(0x9f5556));
        ui.c.fill_rect(Rect::new(b.x, b.bottom() - 1.0, b.w, 1.0), Color::rgb(0xb06667));
    }
    // Bar numbers on the pattern's own bars (its time-signature markers, spec: ui/pattern-time-signature.md §2).
    let bar_px = g.ppt * g.bar as f32;
    let step = if bar_px < 30.0 {
        4
    } else if bar_px < 60.0 {
        2
    } else {
        1
    };
    for (tick, n) in g.bar_lines(g.scroll_x + l.grid.w / g.ppt) {
        let x = g.x_of(tick as f32);
        if (n - 1) % step != 0 || x < l.grid.x - 40.0 {
            continue;
        }
        ui.c.text(Font::new(13), x + 2.0, rr.y + 1.0, t.text_dim, &format!("{n}"));
    }
    // Time markers (§10a): a flag line and the name, drawn like the playlist's marker tabs.
    for (tick, name) in markers {
        let (tick, name) = (*tick, name.as_str());
        let x = g.x_of(tick as f32).round();
        if x < l.grid.x - 200.0 || x > l.grid.right() {
            continue;
        }
        let w = ui.c.text_width(Font::new(12), name) + 8.0;
        let tab = Rect::new(x, rr.y + 1.0, w, 15.0);
        ui.c.fill_rect(tab, t.window_title);
        ui.c.fill_rect(Rect::new(x, rr.y + 1.0, 1.0, rr.h - 1.0), t.text);
        ui.c.text(Font::new(12), x + 4.0, rr.y + 2.0, t.text, name);
    }
    // Play-start marker: an orange downward triangle (§10, colours sampled from FL).
    let mx = g.x_of(marker as f32).round() + 0.5;
    let tri = [(mx - 7.5, rr.y + 2.0), (mx + 7.5, rr.y + 2.0), (mx, rr.y + 11.0)];
    ui.c.fill_polygon(&tri, ui.t.s(0x2f1818));
    let inner = [(mx - 5.5, rr.y + 3.0), (mx + 5.5, rr.y + 3.0), (mx, rr.y + 9.5)];
    ui.c.fill_polygon(&inner, ui.t.h(0xdd9561));
    ui.c.fill_rect(Rect::new(mx - 5.0, rr.y + 3.0, 10.0, 1.0), ui.t.h(0xffc08b));
    ui.c.pop_clip();
}

/// Mark root and sounding notes along the edge of the physical key.
fn key_markers(ui: &mut Ui, face: Rect, black: bool, root: bool, sounding: bool) {
    let (root_color, sounding_color) = ui::piano_keys::marks(black);
    if !root && !sounding {
        return;
    }
    let x = face.right() - 2.0;
    if root && sounding {
        let half = face.h / 2.0;
        ui.c.fill_rect(Rect::new(x, face.y, 2.0, half), root_color);
        ui.c.fill_rect(Rect::new(x, face.y + half, 2.0, half), sounding_color);
    } else {
        ui.c.fill_rect(Rect::new(x, face.y, 2.0, face.h), if root { root_color } else { sounding_color });
    }
}

/// Horizontal shading with shared edges at every DPI scale.
fn key_face(ui: &mut Ui, r: Rect, left: Color, right: Color, flat: bool) {
    let bands = if flat { 1 } else { 6 };
    for i in 0..bands {
        let x0 = r.x + r.w * i as f32 / bands as f32;
        let x1 = r.x + r.w * (i + 1) as f32 / bands as f32;
        ui.c.fill_rect(Rect::new(x0, r.y, x1 - x0, r.h), if flat { right } else { left.mix(right, i as f32 / 5.0) });
    }
}

/// The key labels use the same pitch names and row height as the note grid.
fn key_label(ui: &mut Ui, r: Rect, cy: f32, font: Font, color: Color, name: &str) {
    let w = ui.c.text_width(font, name);
    if w + 5.0 > r.w {
        return;
    }
    ui.c.push_clip(r);
    ui.c.text_mid(font, r.right() - w - 4.0, cy, color, name);
    ui.c.pop_clip();
}

/// Natural keys extend to the middle of adjacent black-key rows. Black keys overlay
/// their shoulders, and the hit test follows the same boundaries.
pub(super) fn keyboard(ui: &mut Ui, s: &State, l: &Layout, g: &Geom, lit: &[i32], root: u8) {
    use ui::piano_keys as keys;
    let k = l.keys;
    ui.hit(k, Action::PianoKeys, "Keyboard");
    ui.c.push_clip(k);
    let flat = false;
    let scale = ui.c.scale();
    let hair = 1.0 / scale;
    let snap = |y: f32| (y * scale).round() / scale;
    let (lo, hi) = g.visible_keys();
    let font = pitch_font(g.row);
    let name = |key| crate::note_names::note_name(&s.session.settings, key);
    for key in (lo - 1).max(0)..=(hi + 1).min(TOP_KEY) {
        if is_black(key) {
            continue;
        }
        let (top, bottom) = g.white_key_span(key);
        let (top, bottom) = (snap(top), snap(bottom));
        let face = Rect::new(k.x, top, k.w - 1.0, (bottom - top).max(0.0));
        let on = lit.contains(&key);
        let root_key = key.rem_euclid(12) == i32::from(root);
        key_face(ui, face, keys::WHITE_LIGHT, keys::WHITE_SHADE, flat);
        ui.c.fill_rect(Rect::new(k.x, bottom - hair, k.w - 1.0, hair), keys::WHITE_EDGE);
        key_markers(ui, face, false, root_key, on);
        if let Some(font) = font.filter(|_| g.row >= 14.0 || root_key || key.rem_euclid(12) == 0) {
            key_label(ui, face, g.y_of(key) + g.row / 2.0, font, keys::WHITE_LABEL, &name(key));
        }
    }
    for key in lo.max(0)..=hi.min(TOP_KEY) {
        if !is_black(key) {
            continue;
        }
        let top = snap(g.y_of(key));
        let bottom = snap(g.y_of(key) + g.row);
        let face = Rect::new(k.x, top, piano::BLACK_KEY_WIDTH, (bottom - top).max(0.0));
        let on = lit.contains(&key);
        key_face(ui, face, keys::BLACK_LIGHT, keys::BLACK_SHADE, flat);
        ui.c.fill_rect(Rect::new(face.right() - hair, top, hair, face.h), keys::BLACK_EDGE);
        ui.c.fill_rect(Rect::new(k.x, bottom - hair, face.w, hair), keys::BLACK_EDGE);
        key_markers(ui, face, true, key.rem_euclid(12) == i32::from(root), on);
        if let Some(font) = font.filter(|_| g.row >= 14.0 || key.rem_euclid(12) == i32::from(root)) {
            key_label(ui, face, g.y_of(key) + g.row / 2.0, font, keys::BLACK_LABEL, &name(key));
        }
    }
    ui.c.pop_clip();
    ui.c.fill_rect(Rect::new(k.right(), l.grid.y, 1.0, k.h), ui.t.s(0x131718));
    ui.c.fill_rect(Rect::new(k.right() + 1.0, l.grid.y, 1.0, k.h), ui.t.s(0x000000));
}

/// Shade amount for a subdivision tick: half-beats stand out over steps, which stand out over finer lines.
fn division_shade(g: &Geom, tick: u32) -> u8 {
    let (bar_start, _, beat) = g.bar_at(tick);
    let rel = tick.saturating_sub(bar_start);
    if beat >= 2 && (rel * 2).is_multiple_of(beat) {
        0x0e
    } else if beat >= 4 && (rel * 4).is_multiple_of(beat) {
        0x0a
    } else {
        0x06
    }
}

/// Vertical step / beat / bar lines over `area`, in `line(fill)` colors per horizontal band.
pub(super) fn columns(
    ui: &mut Ui,
    s: &State,
    g: &Geom,
    area: Rect,
    bands: &[(f32, f32, Color)],
    bar: Color,
    base_row: Color,
    checker: bool,
) {
    let soft_bar = bar.mix(base_row, 0.18).with_alpha(bar.a);
    for (tick, kind) in crate::piano_snap::lines(s, g, area.x, area.right(), ui.c.scale()) {
        let x = g.x_of(tick as f32).floor();
        if x + 1.0 <= area.x || x >= area.right() {
            continue;
        }
        match kind {
            crate::piano_snap::GridLine::Bar => {
                let col = if g.bar_index(tick).is_multiple_of(4) { bar } else { soft_bar };
                ui.c.fill_rect(Rect::new(x, area.y, 1.0, area.h), col);
            }
            crate::piano_snap::GridLine::Beat => {
                for &(y, h, c) in bands {
                    ui.c.fill_rect(Rect::new(x, y, 1.0, h), sub(ui.t, c, 0x14));
                }
            }
            crate::piano_snap::GridLine::Division => {
                let shade = division_shade(g, tick);
                let alt = checker && crate::piano_snap::is_alt_tick(g, tick);
                for &(y, h, c) in bands {
                    let base = if alt { checker_alt(c) } else { c };
                    ui.c.fill_rect(Rect::new(x, y, 1.0, h), sub(ui.t, base, shade));
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct GridPaint<'a> {
    pub range: Option<(f32, f32)>,
    pub spans: &'a [(u32, u16)],
    pub highlights: bool,
    pub lit: &'a [i32],
}

/// Draw the note grid, its time selection and sounding keys.
pub(super) fn grid(ui: &mut Ui, s: &State, l: &Layout, g: &Geom, view: GridPaint<'_>) {
    grid_rows(ui, s, l, g, (l.grid, false), view);
    if let Some((x0, x1)) = view.range {
        let r = Rect::span(x0, x1, l.grid.y, l.grid.bottom()).intersect(&l.grid);
        if r.w > 0.0 {
            grid_rows(ui, s, l, g, (r, true), view);
        }
    }
}

/// The note-grid rows and columns, clipped to `clip` (`selecting` = the red time-selection tint). Rows of the pitch
/// classes light in `spans` from each tick on take the light row colour, the others the dark one (spec:
/// ui/piano-scale-highlighting.md §3). Alternating beat/bar columns add FL Studio's subtle checkerboard contrast.
pub(super) fn grid_rows(
    ui: &mut Ui,
    s: &State,
    l: &Layout,
    g: &Geom,
    (clip, selecting): (Rect, bool),
    view: GridPaint<'_>,
) {
    let t = ui.t;
    let gr = l.grid;
    let (white, black) = if selecting { (t.pr_row_sel, t.pr_row_black_sel) } else { (t.pr_row, t.pr_row_black) };
    let bar = if selecting { ui.t.s(0x0e080c) } else { bar_line(t) };
    let (lo, hi) = g.visible_keys();
    let scale = ui.c.scale();
    let pixel = 1.0 / scale;
    let snap = |v: f32| (v * scale).round() / scale;
    for (i, &(from, light)) in view.spans.iter().enumerate() {
        let x0 = if i == 0 { gr.x } else { snap(g.x_of(from as f32)).max(gr.x) };
        let x1 = view.spans.get(i + 1).map_or(gr.right(), |&(to, _)| snap(g.x_of(to as f32)).min(gr.right()));
        let part = Rect::span(x0, x1.max(x0), gr.y, gr.bottom()).intersect(&clip);
        if part.w <= 0.0 {
            continue;
        }
        ui.c.push_clip(part);
        let mut bands = Vec::with_capacity((hi - lo + 1).max(0) as usize);
        let mut seps = Vec::with_capacity((hi - lo + 1).max(0) as usize);
        for key in lo..=hi {
            let y = snap(g.y_of(key));
            let bottom = snap(g.y_of(key) + g.row);
            let h = (bottom - y - pixel).max(0.0);
            let pc = key.rem_euclid(12);
            let base = if light & 1 << pc != 0 { white } else { black };
            let fill = if view.lit.contains(&key) { base.mix(t.key_lit, 0.16) } else { base };
            ui.c.fill_rect(Rect::new(part.x, y, part.w, h), fill);
            // The line under B (the octave boundary) is darker, more so with Note grid highlights off (§3).
            let d = match (pc, view.highlights) {
                (11, true) => 0x10,
                (11, false) => 0x14,
                _ => 0x0a,
            };
            bands.push((y, h, fill));
            seps.push((bottom - pixel, sub(t, fill, d)));
        }
        for (a, b) in crate::piano_snap::checker_spans(g, part.x, part.right()) {
            let cx0 = g.x_of(a as f32).floor().max(part.x);
            let cx1 = g.x_of(b as f32).floor().min(part.right());
            if cx1 > cx0 {
                for &(y, h, fill) in &bands {
                    ui.c.fill_rect(Rect::new(cx0, y, cx1 - cx0, h), checker_alt(fill));
                }
            }
        }
        for (sy, col) in seps {
            ui.c.fill_rect(Rect::new(part.x, sy, part.w, pixel), col);
        }
        columns(ui, s, g, part, &bands, bar, white, true);
        ui.c.pop_clip();
    }
}
