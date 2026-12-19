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

/// `root`: the pitch class whose keys carry the octave labels, C unless a scale is chosen (spec:
/// ui/piano-scale-highlighting.md §4).
pub(super) fn keyboard(ui: &mut Ui, l: &Layout, g: &Geom, lit: &[i32], root: u8) {
    let t = ui.t;
    let k = l.keys;
    ui.hit(k, Action::PianoKeys, "Keyboard");
    ui.c.push_clip(k);
    // White keys: a stepped horizontal gradient (§4), with a dark right edge. Lemon: flat keys.
    let lemon = super::super::lemon(ui);
    let bands = if lemon { 1 } else { 6 };
    for i in 0..bands {
        let x = k.x + (k.w - 1.0) * i as f32 / bands as f32;
        let w = (k.w - 1.0) / bands as f32 + 1.0;
        let c = if lemon { t.key_white } else { t.key_white_left.mix(t.key_white, i as f32 / (bands - 1) as f32) };
        ui.c.fill_rect(Rect::new(x, k.y, w, k.h), c);
    }
    ui.c.fill_rect(Rect::new(k.right() - 1.0, k.y, 1.0, k.h), ui.t.s(0x7e8289));
    let (lo, hi) = g.visible_keys();
    // Lit white keys: the row plus half of each neighbouring black row (the white-key shape).
    let (row, half) = (g.row, (g.row / 2.0).floor());
    for &key in lit.iter().filter(|&&key| !is_black(key) && (lo..=hi).contains(&key)) {
        let y = g.y_of(key);
        let top = if is_black(key + 1) { y - half } else { y };
        let bottom = if is_black(key - 1) { y + row - 1.0 + half } else { y + row - 1.0 };
        for i in 0..bands {
            let x = k.x + (k.w - 1.0) * i as f32 / bands as f32;
            let w = (k.w - 1.0) / bands as f32 + 1.0;
            let c = if lemon { t.key_lit } else { t.key_lit_left.mix(t.key_lit, i as f32 / (bands - 1) as f32) };
            ui.c.fill_rect(Rect::new(x, top, w, bottom - top), c);
        }
        ui.c.fill_rect(Rect::new(k.right() - 1.0, top, 1.0, bottom - top), t.key_lit_edge);
    }
    let sep = t.key_white_left.shade(-0.12);
    for key in lo..=hi {
        let y = g.y_of(key);
        match key.rem_euclid(12) {
            0 => {
                // C: darker key, extended half a row up on the right; octave label.
                if !lit.contains(&key) && lemon {
                    ui.c.fill_rect(Rect::new(k.x, y - half, k.w - 1.0, row - 1.0 + half), t.key_c);
                } else if !lit.contains(&key) {
                    let left = t.key_white_left.shade(-0.16);
                    ui.c.fill_rect_gradient(Rect::new(k.x, y, 45.0, row - 1.0), left, left, 0.0);
                    ui.c.fill_rect(Rect::new(k.x + 45.0, y - half, k.w - 46.0, row - 1.0 + half), t.key_c);
                }
                if row >= 10.0 && root == 0 {
                    ui.c.text_right(
                        Font::new(12),
                        k.right() - 4.0,
                        y + 1.0 + (row - ROW) / 2.0,
                        t.key_label,
                        &key_name(key),
                    );
                }
                ui.c.fill_rect(Rect::new(k.x, y + row - 1.0, k.w - 1.0, 1.0), sep);
            }
            5 => ui.c.fill_rect(Rect::new(k.x, y + row - 1.0, k.w - 1.0, 1.0), sep),
            _ => {}
        }
        // A scale's root (not C) on a white key: the label on a band of the C key's colour over its right end.
        if root != 0 && row >= 10.0 && key.rem_euclid(12) == i32::from(root) && !is_black(key) {
            if !lit.contains(&key) {
                ui.c.fill_rect(Rect::new(k.x + 45.0, y, k.w - 46.0, row - 1.0), t.key_c);
            }
            ui.c.text_right(Font::new(12), k.right() - 4.0, y + 1.0 + (row - ROW) / 2.0, t.key_label, &key_name(key));
        }
    }
    for key in lo..=hi {
        if is_black(key) {
            let y = g.y_of(key);
            let (left, right) = if lit.contains(&key) {
                (t.key_black_lit_left, t.key_black_lit)
            } else {
                (t.key_black_left, t.key_black)
            };
            if lemon {
                // Rounded at the playing end; the left end runs under the clip.
                ui.c.fill_rrect(Rect::new(k.x - 6.0, y, 51.0, row), 3.0f32.min(row / 2.0), right);
                continue;
            }
            for i in 0..6 {
                let c = left.mix(right, i as f32 / 5.0);
                let x = k.x + if i == 0 { 0.0 } else { 10.0 + 8.0 * (i - 1) as f32 };
                let w = if i == 0 {
                    10.0
                } else if i == 5 {
                    3.0
                } else {
                    8.0
                };
                ui.c.fill_rect(Rect::new(x, y, w, row), c);
            }
        }
    }
    // A scale's root on a black key: light text on the key itself.
    if root != 0 && is_black(i32::from(root)) && row >= 10.0 {
        for key in (lo..=hi).filter(|k| k.rem_euclid(12) == i32::from(root)) {
            let y = g.y_of(key);
            ui.c.text_right(Font::new(12), k.x + 47.0, y + 1.0 + (row - ROW) / 2.0, t.key_white, &key_name(key));
        }
    }
    ui.c.pop_clip();
    // Divider between keyboard and grid.
    ui.c.fill_rect(Rect::new(k.right(), l.grid.y, 1.0, k.h), ui.t.s(0x131718));
    ui.c.fill_rect(Rect::new(k.right() + 1.0, l.grid.y, 1.0, k.h), ui.t.s(0x000000));
}

/// Vertical step / beat / bar lines over `area`, in `line(fill)` colors per horizontal band.
pub(super) fn columns(ui: &mut Ui, g: &Geom, area: Rect, bands: &[(f32, f32, Color)], bar: Color) {
    let step = g.step as f32 * g.ppt;
    let show_steps = step >= 5.0;
    let beat_px = g.beat as f32 * g.ppt;
    let first = (g.scroll_x / g.step as f32).floor() as i64;
    let last = ((g.scroll_x + area.w / g.ppt) / g.step as f32).ceil() as i64;
    for i in first.max(0)..=last {
        let tick = (i * i64::from(g.step)) as u32;
        let x = g.x_of(tick as f32).floor();
        if x < area.x || x >= area.right() {
            continue;
        }
        // The pattern's own bars and beats (spec: ui/pattern-time-signature.md §2: 3/8, a bar every 6 steps).
        let (on_bar, on_beat) = g.line_at(tick);
        if on_bar {
            ui.c.fill_rect(Rect::new(x, area.y, 1.0, area.h), bar);
        } else if on_beat && beat_px >= 4.0 {
            for &(y, h, c) in bands {
                ui.c.fill_rect(Rect::new(x, y, 1.0, h), sub(ui.t, c, 0x12));
            }
        } else if show_steps {
            for &(y, h, c) in bands {
                ui.c.fill_rect(Rect::new(x, y, 1.0, h), sub(ui.t, c, 0x0a));
            }
        }
    }
}

/// `spans`: the light rows from each tick on ([`piano::highlight_spans`]); `highlights`: Note grid highlights.
pub(super) fn grid(
    ui: &mut Ui,
    l: &Layout,
    g: &Geom,
    range: Option<(f32, f32)>,
    spans: &[(u32, u16)],
    highlights: bool,
) {
    grid_rows(ui, l, g, l.grid, false, spans, highlights);
    if let Some((x0, x1)) = range {
        let r = Rect::span(x0, x1, l.grid.y, l.grid.bottom()).intersect(&l.grid);
        if r.w > 0.0 {
            grid_rows(ui, l, g, r, true, spans, highlights);
        }
    }
}

/// The note-grid rows and columns, clipped to `clip` (`selecting` = the red time-selection tint). Rows of the pitch
/// classes light in `spans` from each tick on take the light row colour, the others the dark one (spec:
/// ui/piano-scale-highlighting.md §3).
pub(super) fn grid_rows(
    ui: &mut Ui,
    l: &Layout,
    g: &Geom,
    clip: Rect,
    selecting: bool,
    spans: &[(u32, u16)],
    highlights: bool,
) {
    let t = ui.t;
    let gr = l.grid;
    let (white, black) = if selecting { (t.pr_row_sel, t.pr_row_black_sel) } else { (t.pr_row, t.pr_row_black) };
    let bar = if selecting { ui.t.s(0x0e080c) } else { bar_line(t) };
    let (lo, hi) = g.visible_keys();
    for (i, &(from, light)) in spans.iter().enumerate() {
        let x0 = if i == 0 { gr.x } else { g.x_of(from as f32).round().max(gr.x) };
        let x1 = spans.get(i + 1).map_or(gr.right(), |&(to, _)| g.x_of(to as f32).round().min(gr.right()));
        let part = Rect::span(x0, x1.max(x0), gr.y, gr.bottom()).intersect(&clip);
        if part.w <= 0.0 {
            continue;
        }
        ui.c.push_clip(part);
        let mut bands = Vec::with_capacity((hi - lo + 1).max(0) as usize);
        for key in lo..=hi {
            let y = g.y_of(key);
            let pc = key.rem_euclid(12);
            let fill = if light & 1 << pc != 0 { white } else { black };
            ui.c.fill_rect(Rect::new(gr.x, y, gr.w, g.row - 1.0), fill);
            // The line under B (the octave) is a little darker, more so with Note grid highlights off (§3).
            let d = match (pc, highlights) {
                (11, true) => 0x0c,
                (11, false) => 0x12,
                _ => 0x0a,
            };
            ui.c.fill_rect(Rect::new(gr.x, y + g.row - 1.0, gr.w, 1.0), sub(t, white, d));
            bands.push((y, g.row - 1.0, fill));
        }
        columns(ui, g, gr, &bands, bar);
        ui.c.pop_clip();
    }
}
