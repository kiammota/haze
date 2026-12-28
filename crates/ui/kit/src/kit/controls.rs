// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Canonical DAW controls: combos, value boxes, pills, LEDs, knobs, and fader handles.

use std::f32::consts::PI;

use theme::{Color, Palette};

use crate::{Canvas, Font, Rect};
use super::{bordered, face, spin_mark, triangle, Dir, State, METRICS};

/// Frame-rate independent envelope for signal indicators. Release reaches 5% in 150 ms.
pub fn signal_light(current: f32, target: f32, dt: f32) -> f32 {
    let target = target.clamp(0.0, 1.0);
    let tau = if target > current { 0.008 } else { 0.050 };
    let value = target + (current - target) * (-dt.max(0.0) / tau).exp();
    if target == 0.0 && value < 0.001 { 0.0 } else { value }
}

/// Dropdown combo: dark box, text, right arrow.
pub fn combo(c: &mut Canvas, t: &Palette, r: Rect, text: &str, font: Font, st: State) {
    let m = METRICS;
    if t.style.borderless {
        c.fill_rrect(r, m.radius, face(t.s(0x222427), st));
    } else {
        bordered(c, r, m.radius, t.s(0x4d545a), face(t.s(0x222427), st));
    }
    let lh = c.line_height(font);
    c.text_clip(
        font,
        r.x + 5.0,
        (r.cy() - lh / 2.0).round(),
        r.w - 22.0,
        if st.hover { t.tx(0xffffff) } else { t.text },
        text,
    );
    triangle(c, r.right() - 10.0, r.cy(), 4.0, Dir::Right, if st.hover { t.glyph } else { t.s(0x686c6e) });
}

/// Number box (step counts, track numbers): rounded, light text, spin mark.
pub fn value_box(c: &mut Canvas, t: &Palette, r: Rect, text: &str, font: Font, st: State) {
    if t.style.borderless {
        c.fill_rrect(r, METRICS.radius, face(t.s(0x222427), st));
    } else {
        bordered(c, r, METRICS.radius, t.s(0x4d545a), face(t.s(0x222427), st));
    }
    let lh = c.line_height(font);
    c.text_right(font, r.right() - 9.0, (r.cy() - lh / 2.0).round(), if st.hover { t.glyph } else { t.text }, text);
    spin_mark(c, r.right() - 4.5, r.cy(), t.text_dim);
}

/// A pill-shaped segmented choice (PAT / SONG, picker tabs): active segment filled with the pill colour.
pub fn pill(c: &mut Canvas, t: &Palette, r: Rect, label: &str, font: Font, st: State) {
    if st.on {
        c.fill_rrect(r, r.h / 2.0, t.pill);
        c.text_center(font, r, t.pill_text, label);
    } else {
        if st.hover {
            c.fill_rrect(r, r.h / 2.0, t.button_hi);
        }
        c.text_center(font, r, if st.hover { t.glyph } else { t.text_dim }, label);
    }
}

// ---------------------------------------------------------------- toggles and indicators

/// Round LED (enable switches). `radius` 5 (rack) or 6 (mixer, playlist). Uses the Mute role (green).
pub fn led(c: &mut Canvas, t: &Palette, cx: f32, cy: f32, radius: f32, st: State) {
    let k = radius / 6.0;
    c.fill_circle(cx, cy, radius, if st.hover { t.s(0x6f7173) } else { t.s(0x595b5c) });
    c.fill_circle(cx, cy, 5.0 * k, t.s(0x283028));
    if st.on {
        c.fill_circle(cx, cy, 4.2 * k, t.led(0x3d7803));
        c.fill_circle(cx, cy, 3.4 * k, t.led(0xa0dd48));
        c.fill_circle(cx - 0.6 * k, cy - 0.8 * k, 1.8 * k, t.led(0xe2f5b8));
    } else {
        c.fill_circle(cx, cy, 4.0 * k, t.s(0x1f2a14));
    }
}

/// The same LED geometry, with a dim idle light and brightness driven by a signal level in 0..=1.
pub fn led_level(c: &mut Canvas, t: &Palette, cx: f32, cy: f32, radius: f32, level: f32) {
    // Keep the same geometry and color interpolation at rest and during playback.
    let level = 0.16 + 0.84 * level.clamp(0.0, 1.0);
    let white = Color::rgb(0xffffff);
    let k = radius / 6.0;
    c.fill_circle(cx, cy, radius, t.s(0x595b5c));
    c.fill_circle(cx, cy, 5.0 * k, t.s(0x283028));
    let dark = t.s(0x1f2a14);
    let light = |col: Color| dark.mix(col, level).mix(white, level.powi(4) * 0.8);
    c.fill_circle(cx, cy, 4.2 * k, light(t.led(0x3d7803)));
    c.fill_circle(cx, cy, 3.4 * k, light(t.led(0xa0dd48)));
    c.fill_circle(cx - 0.6 * k, cy - 0.8 * k, 1.8 * k, light(t.led(0xe2f5b8)));
}

/// Square check mark / tick (menus).
pub fn tick(c: &mut Canvas, r: Rect, col: Color) {
    c.polyline(&[(r.x + 3.0, r.cy()), (r.x + r.w * 0.42, r.bottom() - 3.0), (r.right() - 3.0, r.y + 3.0)], 1.8, col);
}

/// Cross (close glyph drawn without an icon).
pub fn cross(c: &mut Canvas, r: Rect, col: Color) {
    c.line(r.x + 4.0, r.y + 4.0, r.right() - 4.0, r.bottom() - 4.0, 1.5, col);
    c.line(r.right() - 4.0, r.y + 4.0, r.x + 4.0, r.bottom() - 4.0, 1.5, col);
}

/// Selection frame (accent outline).
pub fn focus_frame(c: &mut Canvas, t: &Palette, r: Rect, width: f32) {
    c.fill_rect(Rect::new(r.x, r.y, r.w, width), t.accent);
    c.fill_rect(Rect::new(r.x, r.bottom() - width, r.w, width), t.accent);
    c.fill_rect(Rect::new(r.x, r.y, 1.0, r.h), t.accent);
    c.fill_rect(Rect::new(r.right() - 1.0, r.y, 1.0, r.h), t.accent);
}

// ---------------------------------------------------------------- knobs and faders

/// Knob looks. All share the same value mapping: 270° sweep from bottom-left, `bipolar` arcs from the top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum KnobLook {
    /// Toolbar ring knob: dark disc, track ring, value arc and pointer in glyph colour.
    Ring,
    /// Dark glossy ball with a pointer (rack rows, channel windows, swing).
    Ball,
    /// Small row knob (channel rack rows, spec ui/channel-rack.md §3): flat dark ball, light pointer.
    Row,
    /// Mixer knob: halo, gradient ball, optional value arc in the record red.
    Mixer { halo: f32, arc: bool },
}

#[expect(
    clippy::too_many_arguments,
    reason = "The public knob painter exposes geometry, value, appearance and interaction state."
)]
pub fn knob(
    c: &mut Canvas,
    t: &Palette,
    cx: f32,
    cy: f32,
    r: f32,
    value: f32,
    bipolar: bool,
    look: KnobLook,
    st: State,
) {
    let v = value.clamp(0.0, 1.0);
    let start = 0.75 * PI;
    let sweep = 1.5 * PI;
    let a = start + sweep * v;
    let (a0, a1) = if bipolar { (start + sweep / 2.0, a) } else { (start, a) };
    let lift = |col: Color| if st.hover { col.shade(0.08) } else { col };
    match look {
        KnobLook::Ring => {
            let (col, track) = (t.glyph, t.button_hi);
            c.fill_circle(cx, cy, r, lift(track.shade(-0.5)));
            c.arc(cx, cy, r - 1.5, start, sweep, 2.0, track);
            if (a1 - a0).abs() > 0.01 {
                c.arc(cx, cy, r - 1.5, a0.min(a1), (a1 - a0).abs(), 2.0, col);
            }
            c.line(
                cx + (r - 6.0).max(1.0) * a.cos(),
                cy + (r - 6.0).max(1.0) * a.sin(),
                cx + (r - 2.5) * a.cos(),
                cy + (r - 2.5) * a.sin(),
                1.6,
                col,
            );
        }
        KnobLook::Ball => {
            c.fill_circle(cx, cy, r, t.toolbar_line.shade(-0.3));
            c.fill_circle(cx, cy, r - 1.0, lift(t.button_hi.shade(0.02)));
            c.fill_circle(cx, cy + 0.6, r - 2.2, lift(t.sunken_dark.shade(-0.1)));
            c.fill_circle(cx - r * 0.25, cy - r * 0.35, r * 0.35, Color::rgb(0xffffff).with_alpha(14));
            let pc = if st.hover { t.glyph } else { t.glyph.shade(-0.15) };
            c.line(
                cx + r * 0.3 * a.cos(),
                cy + r * 0.3 * a.sin(),
                cx + (r - 2.5) * a.cos(),
                cy + (r - 2.5) * a.sin(),
                (r * 0.2).clamp(1.4, 2.0),
                pc,
            );
        }
        KnobLook::Row => {
            c.fill_circle(cx, cy, r, t.s(0x1e2022));
            c.fill_circle(cx, cy - 0.5, r - 1.0, lift(t.s(0x303234)));
            c.fill_circle(cx, cy + 0.3, r - 1.7, lift(t.s(0x232527)));
            let pc = if st.hover { t.tx(0xffffff) } else { t.tx(0xadb2b6) };
            c.line(cx + 1.2 * a.cos(), cy + 1.2 * a.sin(), cx + (r - 1.9) * a.cos(), cy + (r - 1.9) * a.sin(), 2.0, pc);
        }
        KnobLook::Mixer { halo, arc } => {
            c.fill_circle(cx, cy, halo, t.s(0x1b1d20));
            c.stroke_circle(cx, cy, halo - 0.5, 1.0, t.s(0x16181a));
            c.fill_circle(cx, cy, r + 0.6, t.s(0x16181b));
            c.fill_rect_gradient(Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r), lift(t.s(0x3c3e41)), t.s(0x17191c), r);
            c.arc(cx, cy, r - 0.6, 1.15 * PI, 0.7 * PI, 1.2, t.s(0x55575a));
            if arc && (a1 - a0).abs() > 0.02 {
                c.arc(cx, cy, halo - 2.0, a0.min(a1), (a1 - a0).abs(), (halo * 0.22).max(2.0), t.h(0xce2900));
            }
        }
    }
}

/// Fader handle centred at (cx, cy): grey cap, accent green when selected.
pub fn fader_handle(c: &mut Canvas, t: &Palette, cx: f32, cy: f32, selected: bool, st: State) {
    let h = Rect::new(cx - 7.0, cy - 11.0, 14.0, 23.0);
    c.fill_rrect(h.outset(1.0), 3.0, t.s(0x121416));
    let (top, mid, low) = if selected {
        (t.a(0xc8f56e), t.a(0x8fd236), t.a(0x3f7a10))
    } else if st.hover || st.pressed {
        (t.s(0x7a7e81), t.s(0x55595c), t.s(0x2a2d30))
    } else {
        (t.s(0x6a6e71), t.s(0x46494c), t.s(0x222528))
    };
    c.fill_rect_gradient(Rect::new(h.x, h.y, h.w, 10.0), top, mid, 2.5);
    c.fill_rect_gradient(Rect::new(h.x, h.y + 10.0, h.w, 13.0), mid.shade(-0.25), low, 2.5);
    c.fill_rect(Rect::new(h.x, h.y + 8.0, h.w, 4.0), mid.shade(-0.1));
    c.fill_rect(Rect::new(h.x + 2.0, h.y + 16.0, h.w - 4.0, 1.0), low.shade(-0.4));
}

/// Canonical round switch LED backed by [`theme::design::LedPalette`].
///
/// Unifies the classic orange switch LEDs shared across tools (Tapper, Strum) and Settings checkboxes
/// without duplicating hardcoded hex colours.
pub fn led_switch(
    c: &mut Canvas,
    t: &Palette,
    cx: f32,
    cy: f32,
    radius: f32,
    palette: theme::design::LedPalette,
    st: State,
) {
    let k = radius / 7.0;
    c.fill_circle(cx, cy, radius, t.s(palette.bezel));
    if st.on && !st.disabled {
        c.fill_circle(cx, cy, 6.0 * k, t.h(palette.on_outer));
        c.fill_circle(cx, cy, 4.2 * k, t.h(palette.on_inner));
        c.fill_circle(cx - 1.3 * k, cy - 1.5 * k, 1.8 * k, t.h(palette.on_spec));
    } else {
        let outer = if st.hover && !st.disabled { palette.off_hover } else { palette.off_outer };
        c.fill_circle(cx, cy, 6.0 * k, t.s(outer));
        c.fill_circle(cx, cy, 4.2 * k, t.s(palette.off_inner));
    }
}
