// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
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
        let s: String = chars[..head]
            .iter()
            .chain([&'.', &'.'])
            .chain(chars[chars.len() - tail..].iter())
            .collect();
        if ui.c.text_width(f, &s) <= w {
            return s;
        }
    }
    "..".into()
}

/// One step button (§3), with a red marker at the play position.
/// `odd`: in an odd colour group (red; a group is a beat of the project's signature, §23).
pub(super) fn step_button(
    ui: &mut Ui,
    r: Rect,
    odd: bool,
    on: bool,
    past_len: bool,
    hov: bool,
    playing: bool,
) {
    let t = ui.t;
    let (border, face) = match (past_len, odd) {
        (false, false) => (t.rack_control_border.shade(-0.1), t.step_a),
        (false, true) => (t.rack_control_border.shade(-0.1), t.step_b),
        (true, false) => (t.step_dim_border, t.step_dim_a),
        (true, true) => (t.step_dim_border, t.step_dim_b),
    };
    let face = if on { t.step_on } else { face };
    let face = if hov { face.shade(0.1) } else { face };
    ui::kit::bordered(ui.c, r, ui::kit::METRICS.radius_small, border, face);
    let dash = if playing {
        ui.t.a(0xe03030)
    } else if past_len && !on {
        face.shade(-0.18)
    } else {
        face.shade(-0.55)
    };
    ui.c.fill_rect(Rect::new(r.x + 3.0, r.y + 3.0, r.w - 6.0, 2.0), dash);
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

/// The small up/down spin mark beside a number (§3).
pub(super) fn spin_mark(ui: &mut Ui, x: f32, cy: f32, c: Color) {
    ui::kit::spin_mark(ui.c, x, cy, c);
}

/// The add-channel "+" (§4) under the name column; `bottom` is the window's bottom edge.
pub(super) fn add_button(ui: &mut Ui, x: f32, w: f32, bottom: f32) {
    let area = Rect::span(x + 2.0, x + w, bottom - 26.0, bottom - 5.0);
    crate::views::plus_button(ui, area, Action::RackAdd, "Add a channel");
}

pub fn insert_name(track: u16) -> String {
    if track == 0 {
        "Master".into()
    } else {
        format!("Bus {track}")
    }
}
