// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// "808 A..omic": shorten in the middle until it fits (§13).
pub(super) fn shorten(ui: &mut Ui, f: Font, text: &str, w: f32) -> String {
    if ui.c.text_width(f, text) <= w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut keep = chars.len();
    while keep > 2 {
        keep -= 1;
        let head = keep.div_ceil(2);
        let tail = keep - head;
        let s: String = chars[..head].iter().chain([&'.', &'.']).chain(chars[chars.len() - tail..].iter()).collect();
        if ui.c.text_width(f, &s) <= w {
            return s;
        }
    }
    "..".into()
}

/// One step button (§3): bordered, lighter at the top, a dark dash below the top edge (red at the play position).
/// `odd`: in an odd colour group (red; a group is a beat of the project's signature, §23).
pub(super) fn step_button(ui: &mut Ui, r: Rect, odd: bool, on: bool, past_len: bool, hov: bool, playing: bool) {
    let t = ui.t;
    if super::super::lemon(ui) {
        return lk::step(ui.c, t, r, on, odd, past_len, hov, playing);
    }
    let (border, face) = match (past_len, odd) {
        (false, false) => (t.rack_control_border.shade(-0.1), t.step_a),
        (false, true) => (t.rack_control_border.shade(-0.1), t.step_b),
        (true, false) => (t.step_dim_border, t.step_dim_a),
        (true, true) => (t.step_dim_border, t.step_dim_b),
    };
    let face = if on { t.step_on } else { face };
    let face = if hov { face.shade(0.1) } else { face };
    ui.c.fill_rrect(r, 2.5, border);
    let f = r.inset(1.0);
    if past_len && !on {
        ui.c.fill_rect(f, face);
        ui.c.fill_rect(Rect::new(f.x + 2.0, f.y + 2.0, f.w - 4.0, 2.0), face.shade(-0.18));
        return;
    }
    ui.c.fill_rect_gradient(f, face.shade(0.14), face.shade(-0.12), 1.5);
    // Cap highlight and the dash.
    ui.c.fill_rect(Rect::new(f.x, f.y, f.w, 1.0), face.shade(0.2));
    let dash = if playing { Color::rgb(0xe03030) } else { face.shade(-0.55) };
    ui.c.fill_rect(Rect::new(f.x + 2.0, f.y + 2.0, f.w - 4.0, 2.0), dash);
    ui.c.fill_rect(Rect::new(f.x, f.bottom() - 2.0, f.w, 2.0), face.shade(-0.35));
}

/// Row knob (§3): dark ball, r 7, light pointer from the centre to the rim.
pub(super) fn row_knob(ui: &mut Ui, cx: f32, cy: f32, value: f32) {
    let hov = ui.hovering(Rect::new(cx - 7.5, cy - 7.5, 15.0, 15.0));
    ui::kit::knob(ui.c, ui.t, cx, cy, 7.5, value, false, ui::kit::KnobLook::Row, ui::kit::State::hover(hov));
}

/// Enable LED (§3: ring r 5, green ball).
pub(super) fn rack_led(ui: &mut Ui, cx: f32, cy: f32, on: bool) {
    let hov = ui.hovering(Rect::new(cx - 6.0, cy - 6.0, 12.0, 12.0));
    ui::kit::led(ui.c, ui.t, cx, cy, 5.0, ui::kit::State::hover(hov).with_on(on));
}

/// A sample's waveform in `r` (Show waveform preview, §18): one column a pixel wide each, the peaks of its share of the
/// sample, both channels mixed, around the middle.
pub(super) fn name_wave(ui: &mut Ui, r: Rect, w: &crate::playlist::Wave, c: Color, reversed: bool) {
    let pcm = w.pcm();
    ui::kit::waveform::draw(
        ui.c,
        r,
        f64::from(r.x),
        w.frames,
        w.per,
        w.peaks.len(),
        pcm.as_ref().map(|sample| ui::kit::waveform::Pcm {
            left: &sample.left,
            right: &sample.right,
            mode: ui::kit::waveform::PcmMode::Stereo,
        }),
        if reversed { w.frames as f64 } else { 0.0 },
        (if reversed { -1.0 } else { 1.0 }) * w.frames as f64 / f64::from(r.w.max(1.0)),
        (r.h * 0.5 - 0.5).max(0.5),
        1.0 / ui.c.scale.max(1.0),
        |_| 1.0,
        c,
        None,
        |a, b| w.range(a, b),
    );
}

/// The small green padlock of a locked channel (§10); dimmed when the channel is muted.
pub(super) fn padlock(ui: &mut Ui, cx: f32, cy: f32, on: bool) {
    let c = if on { ui.t.a(0x97da3a) } else { ui.t.s(0x67696b) };
    ui.c.stroke_rrect(Rect::new(cx - 2.5, cy - 6.0, 5.0, 6.0), 2.5, 1.3, c);
    ui.c.fill_rrect(Rect::new(cx - 4.5, cy - 1.5, 9.0, 7.0), 1.0, c);
}

/// The small up/down spin mark beside a number (§3).
pub(super) fn spin_mark(ui: &mut Ui, x: f32, cy: f32, c: Color) {
    ui::kit::spin_mark(ui.c, x, cy, c);
}

/// The add-channel "+" (§4) under the name column; `bottom` is the window's bottom edge.
pub(super) fn add_button(ui: &mut Ui, x: f32, w: f32, bottom: f32) {
    let t = ui.t;
    let area = Rect::span(x + 2.0, x + w, bottom - 26.0, bottom - 5.0);
    let hov = ui.hit(area, Action::RackAdd, "Add a channel");
    let (cx, cy) = ((x + w / 2.0 + 1.5).round() + 0.5, bottom - 15.5);
    let c = if hov { ui.t.h(0xffc63b) } else { ui.t.tx(0xd4dade) };
    let lemon = super::super::lemon(ui);
    if lemon && hov {
        ui.c.fill_rrect(area.inset(1.0), lk::r_btn(t), t.button_hi);
    }
    ui.c.fill_rect(Rect::new(cx - 4.5, cy - 1.0, 9.0, 2.0), c);
    ui.c.fill_rect(Rect::new(cx - 1.0, cy - 4.5, 2.0, 9.0), c);
    if hov && !lemon {
        let (l, r) = (x + 3.0, x + w - 1.0);
        let pts = [
            (l, bottom - 24.0),
            (r, bottom - 24.0),
            (r - 8.0, bottom - 6.0),
            (l + 7.0, bottom - 6.0),
            (l, bottom - 24.0),
        ];
        ui.c.polyline(&pts, 2.0, t.add_hover);
    }
}

pub fn insert_name(track: u16) -> String {
    if track == 0 { "Master".into() } else { format!("Bus {track}") }
}
