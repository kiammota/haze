// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The value box of "Enter value...": field, mode buttons, ✓ / ✗ and caption.
// spec: ui/type-in-value.md §2-3 (the measured layout and shades)

use ui::{Font, Rect};

use crate::app::{Action, State, Ui};
use crate::playlist::TextEdit;
use crate::typein::{self, Target, TiAct, H};

pub fn paint(ui: &mut Ui, s: &State, e: &TextEdit, t: Target, norm: bool) {
    let th = ui.t;
    let r = Rect::new(e.at.0, e.at.1, typein::width(t), H);
    ui.hit(
        r,
        Action::TypeIn(TiAct::Field),
        "Type, Enter accepts, Esc cancels",
    );
    ui.c.fill_rect(r, th.s(0x1b1d1e));
    ui.c.stroke_rrect(r, 0.0, 1.0, th.s(0x607f8f));

    // The field: the text, its selection or the caret.
    let len = crate::line_edit::char_len(&e.text);
    let (cursor, anchor) = if e.sel {
        (len, (len > 0).then_some(0))
    } else {
        (e.cursor, e.anchor)
    };
    let style = crate::line_edit::Style {
        font: Font::new(17),
        text: th.text,
        sel_bg: th.s(0x315d8a),
        sel_text: None,
        caret: th.text,
        caret_w: 1.0,
        sel_pad_x: 1.0,
        sel_inset_y: 2.0,
        caret_inset_y: 4.0,
    };
    let clip = Rect::new(r.x + 6.0, r.y + 2.0, (r.w - 52.0).max(0.0), r.h - 4.0);
    crate::line_edit::draw(
        ui,
        style,
        clip,
        r.y + 6.0,
        &e.text,
        cursor,
        anchor,
        true,
        None,
    );

    // Mode buttons: the knob's unit, then "A" (normalized).
    if let Some((label, name)) = typein::mode_button(t) {
        let buttons = [
            (label, format!("Enter value as: {name}"), false),
            ("A", "Type in normalized value (0-1) or %".to_string(), true),
        ];
        for (i, (label, hint, is_norm)) in buttons.into_iter().enumerate() {
            let b = Rect::new(r.x + 202.0 + 19.0 * i as f32, r.y + 3.0, 18.0, 17.0);
            let hov = ui.hit(b, Action::TypeIn(TiAct::Mode(is_norm)), hint);
            let on = norm == is_norm;
            ui.c.fill_rect(b, th.s(if hov { 0x2a2d2e } else { 0x1b1d1e }));
            ui.c.stroke_rrect(b, 0.0, 1.0, th.s(if on { 0x4a4d4f } else { 0x2a2c2d }));
            ui.c.text_center(
                Font::new(11).bold(),
                b,
                if on { th.text } else { th.text.shade(0.3) },
                label,
            );
        }
    }

    // ✓, ✗ and the caption.
    let dim = th.tx(0x6a6d6e);
    let ok = Rect::new(r.x + 3.0, r.y + 30.0, 16.0, 18.0);
    let ok_hov = ui.hit(ok, Action::TypeIn(TiAct::Accept), "Accept");
    let (cx, cy) = (ok.cx(), ok.cy());
    ui.c.polyline(
        &[(cx - 4.5, cy), (cx - 1.5, cy + 3.5), (cx + 4.5, cy - 4.0)],
        1.5,
        if ok_hov { th.text } else { dim },
    );
    let close = Rect::new(r.x + 23.0, r.y + 30.0, 16.0, 18.0);
    let close_hov = ui.hit(close, Action::TypeIn(TiAct::Close), "Close (Esc)");
    let (cx, cy, c) = (
        close.cx(),
        close.cy(),
        if close_hov { th.text } else { dim },
    );
    ui.c.line(cx - 4.0, cy - 4.0, cx + 4.0, cy + 4.0, 1.5, c);
    ui.c.line(cx - 4.0, cy + 4.0, cx + 4.0, cy - 4.0, 1.5, c);
    let cap = crate::typein_ui::caption(s, t);
    ui.c.text_clip(Font::new(13), r.x + 44.0, r.y + 31.0, r.w - 50.0, dim, &cap);
}
