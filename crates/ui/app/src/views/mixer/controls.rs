// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The current track's green ⬇ (centred on `ay`): where its cables leave.
pub(super) fn down_arrow(ui: &mut Ui, kx: f32, ay: f32) {
    let a = [
        (kx - 3.0, ay - 6.0),
        (kx + 3.0, ay - 6.0),
        (kx + 3.0, ay - 1.0),
        (kx + 7.0, ay - 1.0),
        (kx, ay + 6.0),
        (kx - 7.0, ay - 1.0),
        (kx - 3.0, ay - 1.0),
    ];
    ui.c.fill_polygon(&a, ui.t.accent);
}

/// The send knob from the current track into track `n`, with its level arc (none at zero).
pub(super) fn send_knob(ui: &mut Ui, s: &State, n: u16, kx: f32, ky: f32, level: f64) {
    let id = KnobId::Send(s.selected_mixer, n);
    mixer_knob(ui, kx, ky, 10.0, 13.0, s.knob_at(id, kx, ky, 13.0), None);
    if level > 0.0 {
        // From the knob's zero to its pointer (the arc takes a sweep, not an end angle).
        let sweep = (level as f32).min(1.0) * 1.5 * PI;
        ui.c.arc(kx, ky, 12.5, 0.75 * PI, sweep, 2.0, ui.t.accent);
    }
}

/// The dark round mixer knob: a shaded ball inside a darker halo.
/// `arc`: Some(true) draws the red value arc from the top (pan style), Some(false) from the start.
pub(super) fn mixer_knob(ui: &mut Ui, cx: f32, cy: f32, r: f32, halo: f32, value: f32, arc: Option<bool>) {
    let area = Rect::new(cx - halo, cy - halo, 2.0 * halo, 2.0 * halo);
    let look = ui::kit::KnobLook::Mixer { halo, arc: arc.is_some() };
    crate::views::hover_look(ui, area, |c, t, st| {
        ui::kit::knob(c, t, cx, cy, r, value, arc.unwrap_or(false), look, st)
    });
}

/// Gain marks beside a fader track (+6, 0, -6, -12, -24, -48 dB) with a stronger 0 dB line.
pub(super) fn fader_marks(ui: &mut Ui, mx: f32, track_y1: f32, ly: &Ly, show_labels: bool) {
    let y_top = ly.y(TRACK_Y0);
    let marks: Vec<(f32, f32)> = [6.0, 0.0, -6.0, -12.0, -24.0, -48.0]
        .iter()
        .map(|&db| (db, ly.y(HANDLE_0DB + (0.8 - fader_value(db)) * 440.0).floor()))
        .filter(|&(_, y)| y >= y_top + 1.0 && y < track_y1 - 1.0)
        .collect();
    let (tick, tick_0, rail) = (ui.t.s(0x3a4044), ui.t.s(0x9aa4aa), ui.t.s(0x202324));
    for w in marks.windows(2) {
        let (a, b) = (w[0].1 + 2.0, w[1].1 - 1.0);
        if b > a {
            ui.c.fill_rect(Rect::new(mx - 7.5, a, 4.0, b - a), rail);
            ui.c.fill_rect(Rect::new(mx + 3.5, a, 4.0, b - a), rail);
        }
    }
    for (db, y) in marks {
        let is_zero = db == 0.0;
        let len = if is_zero { 8.0 } else { 6.0 };
        let col = if is_zero { tick_0 } else { tick };
        ui.c.fill_rect(Rect::new(mx - 3.5 - len, y, len, 1.0), col);
        ui.c.fill_rect(Rect::new(mx + 3.5, y, len, 1.0), col);
        if show_labels && matches!(db as i32, 0 | -6 | -12 | -24) {
            let lbl = if is_zero {
                "0"
            } else {
                match db as i32 {
                    -6 => "-6",
                    -12 => "-12",
                    _ => "-24",
                }
            };
            ui.c.text_right(
                Font::new(9),
                mx - 12.5,
                y - 4.5,
                if is_zero { ui.t.s(0xbec6ca) } else { ui.t.s(0x6e767b) },
                lbl,
            );
        }
    }
}

/// Fader value (0..1, 0.8 = 0 dB) of a gain in dB: the inverse of `laws::fader_gain`.
fn fader_value(db: f32) -> f32 {
    0.8 * (10.0 * 10f32.powf(db / 20.0) + 1.0).ln() / 11f32.ln()
}

/// Fader handle centred on (cx, cy): 14 × 23.
pub(super) fn fader_handle(ui: &mut Ui, cx: f32, cy: f32, selected: bool, hov: bool) {
    let area = Rect::new(cx - 9.0, cy - 14.0, 18.0, 28.0);
    let key = crate::motion::key(("fader handle", cx.to_bits()));
    let lit = ui.hover_fade(key, hov, area, crate::motion::SLOT_HOVER);
    if lit >= 1.0 {
        return ui::kit::fader_handle(ui.c, ui.t, cx, cy, selected, ui::kit::State::hover(true));
    }
    ui::kit::fader_handle(ui.c, ui.t, cx, cy, selected, ui::kit::State::hover(false));
    if lit > 0.0 {
        let l = ui.c.begin_layer(area.outset(2.0), false);
        ui::kit::fader_handle(ui.c, ui.t, cx, cy, selected, ui::kit::State::hover(true));
        ui.c.end_layer(l, lit);
    }
}

/// Small solid chevron centred on (x, y), pointing right or left.
pub fn chevron(ui: &mut Ui, x: f32, y: f32, right: bool, c: Color) {
    let d = if right { 1.0 } else { -1.0 };
    let mut g = Glyph::new();
    g.polygon(&[(x - 2.5 * d, y - 4.5), (x + 2.5 * d, y), (x - 2.5 * d, y + 4.5)]);
    ui.c.glyph(c, &g);
}
