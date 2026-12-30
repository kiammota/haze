// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Limit dialog sections and keyboard rendering and hit testing.

use super::*;
use crate::piano_dlg::{KB_W, KEY_W};
use crate::views::piano::{TOP_KEY, is_black, key_name};

/// Limit's keyboard (piano-limit.md §1), window-relative: its left edge; below its section's header top, the name
/// strip's top and the white keys' (the black keys start a pixel higher).
const KB_X: f32 = 8.0;
const STRIP_DY: f32 = 49.0;
const KEYS_DY: f32 = 68.0;
const WHITE_H: f32 = 45.0;
const BLACK_H: f32 = 30.0;
/// The scroll bar under the keys: its band's top below the section's header top, its handle (22 × 3).
const BAR_DY: f32 = 113.0;
const HANDLE_W: f32 = 22.0;
/// A black key's left edge right of the white key under it, by pitch class; it is 8 px wide.
const BLACK_DX: [f32; 12] = [0.0, 8.0, 0.0, 10.0, 0.0, 0.0, 8.0, 0.0, 9.0, 0.0, 10.0, 0.0];

/// Window-relative top of Limit's keyboard section, under the first section, open or collapsed.
fn kb_top(d: &dlg::Ui) -> f32 {
    28.0 + 20.0 + if d.collapsed[0] { 0.0 } else { PANELS[0] } + 7.0
}

/// Key `k`'s left edge (px from C0's) and width.
fn key_span(k: i32) -> (f32, f32) {
    if is_black(k) {
        (dlg::white_x(k) + BLACK_DX[k.rem_euclid(12) as usize], 8.0)
    } else {
        (dlg::white_x(k), KEY_W)
    }
}

/// The white key `wi` white keys up from C0.
fn white_key(wi: i32) -> i32 {
    12 * wi.div_euclid(7) + [0, 2, 4, 5, 7, 9, 11][wi.rem_euclid(7) as usize]
}

/// The key under screen point (`x`, `y`) of Limit's keyboard: a black key where one is drawn, else the white key. On
/// the name strip (`strip`) a black key counts at any height.
pub fn kb_key(s: &State, x: f32, y: f32, strip: bool) -> i32 {
    let (win, d) = (rect(s), &s.piano_dlg);
    let px = x - win.x - KB_X + d.kb_scroll;
    let white = white_key((px / KEY_W).floor() as i32);
    let black_row = strip || y < win.y + kb_top(d) + KEYS_DY - 1.0 + BLACK_H;
    let on = |k: i32| {
        let (l, w) = key_span(k);
        is_black(k) && px >= l && px < l + w
    };
    let k = [white - 1, white + 1]
        .into_iter()
        .find(|&k| black_row && on(k))
        .unwrap_or(white);
    k.clamp(0, TOP_KEY)
}

/// The scroll bar's handle (screen).
pub fn kb_handle(s: &State) -> Rect {
    let (win, d) = (rect(s), &s.piano_dlg);
    let x = KB_X + d.kb_scroll / dlg::kb_max() * (KB_W - HANDLE_W);
    Rect::new(win.x + x, win.y + kb_top(d) + BAR_DY + 7.0, HANDLE_W, 3.0)
}

/// Keyboard scroll (px) per px the handle moves.
pub fn kb_scroll_per_px() -> f32 {
    dlg::kb_max() / (KB_W - HANDLE_W)
}

/// Limit (piano-limit.md §1): the Key / scale restriction section and the Keyboard range / transpose section.
pub(super) fn limit(ui: &mut Ui, s: &State, x0: f32, y0: f32) {
    let t = ui.t;
    let lf = Font::new(15);
    let d = &s.piano_dlg;
    let set = &d.limit;
    let y1 = 28.0;
    section(ui, s, x0, y0, y1, 0, "Key / scale restriction");
    if !d.collapsed[0] {
        label(ui, lf, x0 + 71.0, y0 + y1 + 38.0, 1, t.text, "Key / scale");
        label(ui, lf, x0 + 71.0, y0 + y1 + 70.0, 1, t.text, "Snap");
        for (x, y, w, act, text, hint) in [
            (
                78.0,
                27.0,
                34.0,
                Act::KeyMenu,
                crate::limit::KEYS[usize::from(set.key % 12)],
                "Key: the scale's first note",
            ),
            (
                114.0,
                27.0,
                120.0,
                Act::ScaleMenu,
                set.scale_name(),
                "Scale: the notes move to its keys",
            ),
            (
                78.0,
                59.0,
                74.0,
                Act::SnapMenu,
                set.snap.name(),
                "Snap: where a note halfway between two keys goes",
            ),
        ] {
            let r = Rect::new(x0 + x, y0 + y1 + y, w, 22.0);
            let hov = ui.hit(r, Action::PianoDlg(act), hint);
            crate::views::menu_combo(ui, r, text, lf, kit::State::hover(hov));
        }
    }
    let y2 = kb_top(d);
    let (lo, hi) = set.shown_range();
    let mut head = format!(
        "Keyboard range ({}..{}) / transpose",
        key_name(i32::from(lo)),
        key_name(i32::from(hi))
    );
    if set.transpose != 0 {
        head += &format!(" ({:+})", set.transpose);
    }
    section(ui, s, x0, y0, y2, 1, &head);
    if d.collapsed[1] {
        return;
    }
    switch(
        ui,
        s,
        x0,
        y0,
        22.0,
        y2 + 34.0,
        Act::Wrap,
        "Wrap to top / bottom",
        "Wrap: keys above the range go to its bottom, keys below to its top",
        lf,
        false,
    );
    keyboard(ui, s, x0 + KB_X, y0 + y2);
    let strip = Rect::new(x0 + KB_X, y0 + y2 + STRIP_DY, KB_W, 18.0);
    ui.hit(
        strip,
        Action::PianoDlg(Act::Ruler),
        "Range: click or drag, the nearer end follows",
    );
    ui.hit(
        Rect::new(
            strip.x,
            strip.bottom(),
            KB_W,
            KEYS_DY - STRIP_DY - 18.0 + WHITE_H,
        ),
        Action::PianoDlg(Act::Keys),
        "Transpose: click or drag, the key becomes C5",
    );
    let bar = Rect::new(strip.x, y0 + y2 + BAR_DY, KB_W, 17.0);
    let hov = ui.hit(bar, Action::PianoDlg(Act::Scroll), "Scroll the keyboard");
    let handle = kb_handle(s);
    let ink = if hov { t.s(0x3c4043) } else { t.s(0x1f2123) };
    ui.c.fill_rect(handle, ink);
}

/// One of Limit's sections, its header bar at window-relative `y`: the name on a darker tab, the arrow that collapses it
/// (the name then ends in "…"), and the panel under it while open.
fn section(ui: &mut Ui, s: &State, x0: f32, y0: f32, y: f32, i: u8, name: &str) {
    let t = ui.t;
    let shut = s.piano_dlg.collapsed[usize::from(i)];
    let head = Rect::new(x0 + 7.0, y0 + y, 418.0, 20.0);
    let full = Rect::new(
        head.x,
        head.y,
        head.w,
        head.h + if shut { 0.0 } else { PANELS[usize::from(i)] },
    );
    ui.c.fill_rect(full, t.s(0x25272a));
    ui.c.fill_rect(head, t.s(0x232427));
    let text = if shut {
        format!("{name}…")
    } else {
        name.to_string()
    };
    let f = Font::new(14).bold();
    let right = head.x + ui.c.text_width(f, &text) + 16.0;
    let mut g = Glyph::new();
    g.polygon(&[
        (head.x, head.y),
        (right, head.y),
        (right - 6.0, head.bottom()),
        (head.x, head.bottom()),
    ]);
    ui.c.glyph(t.s(0x1e2023), &g);
    label(ui, f, head.x + 5.0, head.cy(), -1, t.text, &text);
    let arrow = Rect::new(head.right() - 20.0, head.y, 20.0, head.h);
    let hov = ui.hit(
        arrow,
        Action::PianoDlg(Act::Collapse(i)),
        if shut {
            "Show this section"
        } else {
            "Hide this section (it still applies)"
        },
    );
    kit::chevron(
        ui.c,
        arrow.cx(),
        arrow.cy(),
        4.5,
        if shut { Dir::Down } else { Dir::Up },
        if hov { t.tx(0xffffff) } else { t.text_dim },
    );
}

/// Limit's keyboard, its left edge at screen `x`, its section's header top at `y`: the name strip and the keys, light
/// inside the range, and the green key (the one that becomes C5).
fn keyboard(ui: &mut Ui, s: &State, x: f32, y: f32) {
    let t = ui.t;
    let d = &s.piano_dlg;
    let set = &d.limit;
    let (lo, hi) = set.shown_range();
    let (lo, hi) = (i32::from(lo), i32::from(hi));
    let inside = |k: i32| (lo..=hi).contains(&k);
    let green = set.green();
    let green_ink = |k: i32| {
        if inside(k) {
            t.h(0x5bcc86)
        } else {
            t.h(0x688e7d)
        }
    };
    let c0 = x - d.kb_scroll;
    let (strip_y, keys_y) = (y + STRIP_DY, y + KEYS_DY);
    ui.c.push_clip(Rect::new(x, strip_y, KB_W, KEYS_DY - STRIP_DY + WHITE_H));
    // The name strip: the range's span light, the green key's column through it.
    ui.c.fill_rect(Rect::new(x, strip_y, KB_W, 18.0), t.s(0x868a91));
    let (a, (b, bw)) = (key_span(lo).0, key_span(hi));
    ui.c.fill_rect(Rect::new(c0 + a, strip_y, b + bw - a, 18.0), t.s(0xbabec5));
    let (gx, gw) = key_span(green);
    ui.c.fill_rect(Rect::new(c0 + gx, strip_y, gw, 18.0), green_ink(green));
    // White keys, then the black keys over them.
    let first = (d.kb_scroll / KEY_W).floor() as i32;
    let keys: Vec<i32> = (first..first + (KB_W / KEY_W) as i32 + 2)
        .map(white_key)
        .filter(|&k| (0..=TOP_KEY).contains(&k))
        .collect();
    for &k in &keys {
        let r = Rect::new(c0 + dlg::white_x(k), keys_y, KEY_W, WHITE_H);
        if k == green {
            ui.c.fill_rect(r, green_ink(k));
        } else if !inside(k) {
            ui.c.fill_rect_gradient(r, t.s(0x868a91), t.s(0x8c9197), 0.0);
        } else if k % 12 == 0 {
            ui.c.fill_rect(r, t.s(0xbabec5));
        } else {
            ui.c.fill_rect_gradient(r, t.s(0xbabfc5), t.s(0xced2da), 0.0);
        }
    }
    for k in keys
        .iter()
        .map(|&k| k + 1)
        .filter(|&k| is_black(k) && k <= TOP_KEY)
    {
        let (l, w) = key_span(k);
        let r = Rect::new(c0 + l, keys_y - 1.0, w, BLACK_H);
        let face = Rect::new(r.x, r.y, w - 2.0, BLACK_H - 7.0);
        if k == green {
            ui.c.fill_rect(r, green_ink(k));
        } else if inside(k) {
            ui.c.fill_rect(r, t.s(0x2f3031));
            ui.c.fill_rect_gradient(face, t.s(0x38393a), t.s(0x4f5051), 0.0);
        } else {
            ui.c.fill_rect(r, t.s(0x5b5e63));
            ui.c.fill_rect(face, t.s(0x616469));
        }
    }
    // The names: every C, and the range's two ends darker.
    let f = Font::new(12);
    for &k in keys.iter().filter(|&&k| k % 12 == 0 && k != lo && k != hi) {
        label(
            ui,
            f,
            c0 + dlg::white_x(k) + 2.0,
            strip_y + 9.0,
            -1,
            t.s(0x5a5d62),
            &key_name(k),
        );
    }
    for k in [lo, hi] {
        label(
            ui,
            f.bold(),
            c0 + key_span(k).0 + 2.0,
            strip_y + 9.0,
            -1,
            t.s(0x15171a),
            &key_name(k),
        );
    }
    ui.c.pop_clip();
}
