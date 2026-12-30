// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub(super) fn overview(
    ui: &mut Ui,
    s: &State,
    l: &Layout,
    g: &Geom,
    notes: &[Note],
    ch: Option<u16>,
) {
    let t = ui.t;
    let o = l.overview;
    // Horizontal scroll bar over the pattern plus room to scroll on (half a screen past the
    // pattern or the current view).
    let view = l.grid.w / g.ppt;
    let len = piano::pattern_length(&s.session, s.pattern()) as f32;
    let span = s
        .piano
        .bar_span
        .unwrap_or(len.max(g.scroll_x + view) + view / 2.0);
    // Scroll arrows at both ends (§1a); the bar runs between them (small scroll bars: no arrows).
    let arrow = if super::super::small_scrollbars() {
        0.0
    } else {
        19.0
    };
    if arrow > 0.0 {
        arrow_button(ui, Rect::new(o.x, o.y, arrow, o.h), 0, Scroll::PianoX);
        arrow_button(
            ui,
            Rect::new(l.grid.right() - arrow, o.y, arrow, o.h),
            1,
            Scroll::PianoX,
        );
    }
    corner_button(ui, s, Rect::new(l.vscroll.x, o.y, l.vscroll.w, o.h));
    let track = Rect::new(
        o.x + arrow,
        o.y,
        (l.grid.right() - o.x - 2.0 * arrow).max(0.0),
        o.h,
    );
    super::super::scrollbar(
        ui,
        track,
        false,
        g.scroll_x * g.ppt,
        l.grid.w,
        span * g.ppt,
        Scroll::PianoX,
    );
    // Mini-map inside the scrollbar track: 2 px note bars auto-ranged vertically to the channel's pitch span.
    if track.w > 2.0 && span > 0.0 {
        let mut lo = TOP_KEY;
        let mut hi = 0;
        let mut any = false;
        for n in notes.iter().filter(|n| Some(n.channel) == ch) {
            let k = i32::from(n.key);
            lo = lo.min(k);
            hi = hi.max(k);
            any = true;
        }
        if any {
            let pad = ((12 - (hi - lo)).max(2) / 2).max(2);
            let k_lo = (lo - pad).max(0) as f32;
            let k_hi = (hi + pad).min(TOP_KEY) as f32;
            let k_span = (k_hi - k_lo).max(1.0);
            let dash = t.note_top.mix(t.note_bottom, 0.35);
            ui.c.push_clip(track);
            for n in notes.iter().filter(|n| Some(n.channel) == ch) {
                let x = track.x + n.position as f32 / span * track.w;
                let w = (piano::shown_len(&s.session, n) as f32 / span * track.w).max(2.0);
                let norm = ((f32::from(n.key) - k_lo) / k_span).clamp(0.0, 1.0);
                let y = track.y + 3.0 + (1.0 - norm) * (track.h - 8.0).max(1.0);
                ui.c.fill_rect(Rect::new(x, y.round(), w, 2.0), dash);
            }
            ui.c.pop_clip();
        }
    }
}

pub(super) fn ruler(
    ui: &mut Ui,
    l: &Layout,
    g: &Geom,
    range: Option<(f32, f32)>,
    head_tick: f32,
    playing: bool,
    markers: &[(u32, String)],
) {
    let t = ui.t;
    ui.hit(
        Rect::new(l.grid.x, l.ruler.y, l.grid.w, l.ruler.h),
        Action::PianoRuler,
        "Drag: move the play start - right-drag: select a time range",
    );
    // The content keeps to the bottom 19 px; small scroll bars make the ruler taller, the extra band plain.
    ui.c.fill_rect(
        Rect::new(l.ruler.x, l.ruler.y, l.ruler.w, l.ruler.h - 19.0),
        t.ruler,
    );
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
        ui.c.fill_rect(
            Rect::new(b.x, b.bottom() - 2.0, b.w, 1.0),
            Color::rgb(0x9f5556),
        );
        ui.c.fill_rect(
            Rect::new(b.x, b.bottom() - 1.0, b.w, 1.0),
            Color::rgb(0xb06667),
        );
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
        ui.c.text(
            Font::new(13),
            x + 2.0,
            rr.y + 1.0,
            t.text_dim,
            &format!("{n}"),
        );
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
    // Canonical playhead head in the piano roll ruler (follows active playback tick or stopped start marker).
    let mx = g.x_of(head_tick);
    ui::kit::playhead::draw_head(ui.c, t, mx, rr.y + 1.0, playing);
    ui.c.pop_clip();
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
    let scale = ui.c.scale();
    let hair = 1.0 / scale;
    let snap = |y: f32| (y * scale).round() / scale;
    let (lo, hi) = g.visible_keys();
    let font = pitch_font(g.row);
    let name = |key| crate::note_names::note_name(&s.session.settings, key);
    let t = ui.t;
    let hov_key = s.piano.hover_key;
    let black_lit = t.h(0xe86c16);
    for key in (lo - 1).max(0)..=(hi + 1).min(TOP_KEY) {
        if is_black(key) {
            continue;
        }
        let (top, bottom) = g.white_key_span(key);
        let (top, bottom) = (snap(top), snap(bottom));
        let face = Rect::new(k.x, top, k.w - 1.0, (bottom - top).max(0.0));
        let on = lit.contains(&key);
        let hov = hov_key == Some(key);
        let is_c = key.rem_euclid(12) == 0;
        let root_key = key.rem_euclid(12) == i32::from(root);
        let base = if is_c { t.key_c } else { keys::WHITE_LIGHT };
        let fill = if on {
            t.key_lit
        } else if hov {
            base.mix(t.key_lit, 0.22)
        } else {
            base
        };
        ui.c.fill_rect(face, fill);
        ui.c.fill_rect(
            Rect::new(k.x, bottom - hair, k.w - 1.0, hair),
            keys::WHITE_EDGE,
        );
        let show_label = s.piano.all_key_labels || root_key || is_c;
        if let Some(font) = font.filter(|_| show_label) {
            let col = if on {
                t.key_lit_edge.shade(-0.35)
            } else {
                keys::WHITE_LABEL
            };
            key_label(ui, face, g.y_of(key) + g.row / 2.0, font, col, &name(key));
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
        let hov = hov_key == Some(key);
        let root_key = key.rem_euclid(12) == i32::from(root);
        let fill = if on {
            black_lit
        } else if hov {
            keys::BLACK_SHADE.mix(black_lit, 0.30)
        } else {
            keys::BLACK_SHADE
        };
        ui.c.fill_rect(face, fill);
        let show_label = s.piano.all_key_labels || root_key;
        if let Some(font) = font.filter(|_| show_label) {
            key_label(
                ui,
                face,
                g.y_of(key) + g.row / 2.0,
                font,
                keys::BLACK_LABEL,
                &name(key),
            );
        }
    }
    ui.c.pop_clip();
    ui.c.fill_rect(Rect::new(k.right(), l.grid.y, 1.0, k.h), ui.t.s(0x131718));
    ui.c.fill_rect(
        Rect::new(k.right() + 1.0, l.grid.y, 1.0, k.h),
        ui.t.s(0x000000),
    );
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
// Grid rendering needs the geometry, bands, and colors together.
#[allow(clippy::too_many_arguments)]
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
                let col = if g.bar_index(tick).is_multiple_of(4) {
                    bar
                } else {
                    soft_bar
                };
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
    let (white, black) = if selecting {
        (t.pr_row_sel, t.pr_row_black_sel)
    } else {
        (t.pr_row, t.pr_row_black)
    };
    let bar = if selecting {
        ui.t.s(0x0e080c)
    } else {
        bar_line(t)
    };
    let (lo, hi) = g.visible_keys();
    let scale = ui.c.scale();
    let pixel = 1.0 / scale;
    let snap = |v: f32| (v * scale).round() / scale;
    for (i, &(from, light)) in view.spans.iter().enumerate() {
        let x0 = if i == 0 {
            gr.x
        } else {
            snap(g.x_of(from as f32)).max(gr.x)
        };
        let x1 = view.spans.get(i + 1).map_or(gr.right(), |&(to, _)| {
            snap(g.x_of(to as f32)).min(gr.right())
        });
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
            let fill = if light & 1 << pc != 0 { white } else { black };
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
