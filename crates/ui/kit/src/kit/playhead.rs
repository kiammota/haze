// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Canonical playhead asset shared by every timeline and preview in the UI.
//!
//! Draws a warm amber-gold playhead with a bevelled downward-pointing head,
//! soft directional glow/shadow around the vertical line, and a vertical
//! luminous shader sweep driven deterministically by playback position.

use theme::design::PlayheadPalette;
use theme::{Color, Palette};

use crate::{Canvas, Rect};

/// Left horizontal damage margin (logical px) required to repaint the glow trail and head cleanly.
pub const DAMAGE_LEFT: f32 = 16.0;
/// Right horizontal damage margin (logical px) required to repaint the forward halo and head cleanly.
pub const DAMAGE_RIGHT: f32 = 12.0;
/// Total horizontal damage width (`DAMAGE_LEFT + DAMAGE_RIGHT`).
pub const DAMAGE_WIDTH: f32 = DAMAGE_LEFT + DAMAGE_RIGHT;

/// Deterministic shader sweep phase in `0.0..1.0` derived from a playback tick (or scaled seconds).
///
/// Keeping the sweep tied to playback position preserves the event-driven, idle-loop-free UI model.
pub fn phase(pos: f64) -> f32 {
    if !pos.is_finite() {
        return 0.0;
    }
    // One full vertical sweep every ~2 beats (192 ticks at 96 PPQ).
    ((pos.rem_euclid(192.0)) / 192.0) as f32
}

#[inline]
fn snap(v: f32, scale: f32) -> f32 {
    (v * scale).round() / scale
}

/// Resolves the playhead color stops through the active theme palette so theme tinting works
/// seamlessly while preserving the signature amber-gold look on the default theme.
fn resolved_colors(t: &Palette) -> (Color, Color, Color, Color, Color, Color, Color) {
    let p = PlayheadPalette::DEFAULT;
    let head_top = t.h(p.head_top);
    let head_mid = t.h(p.head_mid);
    let head_tip = t.h(p.head_tip);
    let spec = t.h(p.specular);
    let glow = t.h(p.glow);
    let rim = Color::rgb(p.rim);
    let shadow = Color::rgb(p.shadow);
    (head_top, head_mid, head_tip, spec, glow, rim, shadow)
}

/// Draws the canonical downward-pointing playhead head in a time ruler, centred at `x` with top at `top_y`.
pub fn draw_head(c: &mut Canvas, t: &Palette, x: f32, top_y: f32, active: bool) {
    let scale = c.scale();
    let cx = snap(x, scale);
    let y = snap(top_y, scale);
    let (head_top, head_mid, head_tip, spec, glow, rim, shadow) = resolved_colors(t);

    // Subtle soft drop shadow behind the head.
    let drop_poly = [
        (cx - 7.5, y + 0.5),
        (cx + 7.5, y + 0.5),
        (cx + 7.5, y + 4.5),
        (cx, y + 12.0),
        (cx - 7.5, y + 4.5),
    ];
    c.fill_polygon(&drop_poly, shadow.with_alpha(95));

    // Crisp dark rim outlining the head.
    let rim_poly = [
        (cx - 6.8, y),
        (cx + 6.8, y),
        (cx + 6.8, y + 3.6),
        (cx, y + 10.6),
        (cx - 6.8, y + 3.6),
    ];
    c.fill_polygon(&rim_poly, rim);

    // Lower tip bevel (richer amber).
    let lower_poly = [
        (cx - 5.4, y + 1.0),
        (cx + 5.4, y + 1.0),
        (cx + 5.4, y + 3.3),
        (cx, y + 9.2),
        (cx - 5.4, y + 3.3),
    ];
    let body_low = if active { head_tip } else { head_tip.shade(-0.08) };
    c.fill_polygon(&lower_poly, body_low);

    // Mid body (warm amber-gold).
    let mid_poly = [
        (cx - 5.2, y + 1.0),
        (cx + 5.2, y + 1.0),
        (cx + 5.2, y + 3.0),
        (cx, y + 7.6),
        (cx - 5.2, y + 3.0),
    ];
    let body_mid = if active { head_mid } else { head_mid.shade(-0.06) };
    c.fill_polygon(&mid_poly, body_mid);

    // Bright upper crown highlight.
    let top_poly = [
        (cx - 4.8, y + 1.0),
        (cx + 4.8, y + 1.0),
        (cx + 4.2, y + 3.0),
        (cx, y + 4.8),
        (cx - 4.2, y + 3.0),
    ];
    let body_top = if active { head_top } else { head_top.shade(-0.06) };
    c.fill_polygon(&top_poly, body_top);

    // Specular glint along the top edge.
    c.fill_rect(
        Rect::new(cx - 4.4, y + 1.0, 8.8, 1.0),
        spec.with_alpha(if active { 220 } else { 145 }),
    );

    // Subtle warm halo at the base of the tip linking head and vertical beam.
    if active {
        c.fill_rect(Rect::new(cx - 2.0, y + 9.0, 4.0, 2.5), glow.with_alpha(75));
    }
}

/// Draws the canonical vertical playhead beam from `top_y` to `bottom_y` centred at `x`,
/// including directional amber-gold glow, subtle contrast shadow, core beam, and animated shader sweep.
pub fn draw_line(c: &mut Canvas, t: &Palette, x: f32, top_y: f32, bottom_y: f32, playing: bool, sweep_phase: f32) {
    let h = bottom_y - top_y;
    if h <= 0.0 {
        return;
    }
    let scale = c.scale();
    let cx = snap(x, scale);
    let (head_top, head_mid, head_tip, spec, glow, _rim, shadow) = resolved_colors(t);
    let intensity = if playing { 1.0_f32 } else { 0.72_f32 };

    // 1. Directional warm glow & soft shadow trail (wider on the trailing/left side like FL's playhead shader).
    // Trailing side (left of x): 11 logical px smooth quadratic falloff.
    const TRAIL_LEFT: i32 = 11;
    for step in 1..=TRAIL_LEFT {
        let u = 1.0 - (step as f32 / (TRAIL_LEFT + 1) as f32);
        let alpha = (u * u * 105.0 * intensity).round().clamp(0.0, 255.0) as u8;
        if alpha > 0 {
            let col = glow.mix(head_tip, 1.0 - u).with_alpha(alpha);
            c.fill_rect(Rect::new(cx - 1.0 - step as f32, top_y, 1.0, h), col);
        }
    }
    // Leading side (right of x): 5 logical px soft warm halo.
    const TRAIL_RIGHT: i32 = 5;
    for step in 1..=TRAIL_RIGHT {
        let u = 1.0 - (step as f32 / (TRAIL_RIGHT + 1) as f32);
        let alpha = (u * u * 68.0 * intensity).round().clamp(0.0, 255.0) as u8;
        if alpha > 0 {
            c.fill_rect(Rect::new(cx + 1.0 + (step - 1) as f32, top_y, 1.0, h), glow.with_alpha(alpha));
        }
    }

    // 2. Crisp dark contrast shadow hugging the core beam so it pops over bright notes and clips.
    let shadow_a = if playing { 85 } else { 65 };
    c.fill_rect(Rect::new(cx - 2.0, top_y, 1.0, h), shadow.with_alpha(shadow_a));
    c.fill_rect(Rect::new(cx + 1.0, top_y, 1.0, h), shadow.with_alpha(shadow_a));

    // 3. Core luminous amber-gold beam (2 logical px, subtle vertical gradient).
    let core_top = if playing { head_top } else { head_mid };
    let core_bot = if playing { head_tip.mix(head_mid, 0.45) } else { head_tip.shade(-0.05) };
    c.fill_rect_gradient(Rect::new(cx - 1.0, top_y, 2.0, h), core_top, core_bot, 0.0);

    // 4. Luminous vertical shader sweep passing along the playhead beam.
    let p = if playing { sweep_phase.rem_euclid(1.0) } else { 0.12 };
    let band_h = (h * 0.28).clamp(28.0, 160.0).min(h);
    let half_band = band_h * 0.5;
    let center_y = top_y + p * h;

    // Upper half of sweep (transparent -> peak).
    let y0 = (center_y - half_band).max(top_y);
    let y_mid = center_y.clamp(top_y, bottom_y);
    let y1 = (center_y + half_band).min(bottom_y);

    let peak_core = spec.with_alpha(if playing { 225 } else { 110 });
    let peak_halo = head_top.with_alpha(if playing { 92 } else { 42 });
    let zero_core = spec.with_alpha(0);
    let zero_halo = head_top.with_alpha(0);

    if y_mid > y0 + 0.5 {
        c.fill_rect_gradient(Rect::new(cx - 3.5, y0, 7.0, y_mid - y0), zero_halo, peak_halo, 0.0);
        c.fill_rect_gradient(Rect::new(cx - 1.0, y0, 2.0, y_mid - y0), zero_core, peak_core, 0.0);
    }
    if y1 > y_mid + 0.5 {
        c.fill_rect_gradient(Rect::new(cx - 3.5, y_mid, 7.0, y1 - y_mid), peak_halo, zero_halo, 0.0);
        c.fill_rect_gradient(Rect::new(cx - 1.0, y_mid, 2.0, y1 - y_mid), peak_core, zero_core, 0.0);
    }
}

/// Draws FL Studio-style luminous amber-gold flares directly along the vertical playhead line
/// at every active note's vertical span `(y_top, y_bottom)`.
///
/// Stays strictly within `[-DAMAGE_LEFT, +DAMAGE_RIGHT]` horizontally so existing playhead
/// damage rects repaint and clear every flare without artifacts.
pub fn draw_line_hits(
    c: &mut Canvas,
    t: &Palette,
    x: f32,
    top_y: f32,
    bottom_y: f32,
    hits: &[(f32, f32)],
) {
    if hits.is_empty() || bottom_y <= top_y {
        return;
    }
    let scale = c.scale();
    let cx = snap(x, scale);
    let (head_top, _head_mid, _head_tip, spec, glow, _rim, _shadow) = resolved_colors(t);

    let draw_band = |c: &mut Canvas, rx: f32, rw: f32, y0: f32, yt: f32, yb: f32, y1: f32, col: Color| {
        let zero = col.with_alpha(0);
        if yt > y0 + 0.5 {
            c.fill_rect_gradient(Rect::new(rx, y0, rw, yt - y0), zero, col, 0.0);
        }
        if yb > yt {
            c.fill_rect(Rect::new(rx, yt, rw, yb - yt), col);
        }
        if y1 > yb + 0.5 {
            c.fill_rect_gradient(Rect::new(rx, yb, rw, y1 - yb), col, zero, 0.0);
        }
    };

    for &(raw_top, raw_bot) in hits {
        let yt = raw_top.max(top_y);
        let yb = raw_bot.min(bottom_y);
        if yb <= yt {
            continue;
        }
        let note_h = yb - yt;
        let pad_outer = (note_h * 1.35).clamp(12.0, 24.0);
        let pad_mid = (note_h * 0.95).clamp(8.0, 18.0);
        let pad_core = (note_h * 0.35).clamp(3.0, 8.0);

        let o0 = (yt - pad_outer).max(top_y);
        let o1 = (yb + pad_outer).min(bottom_y);
        let m0 = (yt - pad_mid).max(top_y);
        let m1 = (yb + pad_mid).min(bottom_y);
        let c0 = (yt - pad_core).max(top_y);
        let c1 = (yb + pad_core).min(bottom_y);

        // Layered horizontal/vertical golden bloom along the playhead line.
        draw_band(c, cx - 10.0, 17.0, o0, yt, yb, o1, glow.with_alpha(42));
        draw_band(c, cx - 6.0, 11.0, m0, yt, yb, m1, head_top.with_alpha(78));
        draw_band(c, cx - 3.0, 6.0, m0, yt, yb, m1, head_top.with_alpha(130));
        // Hot luminous core right on the playhead beam where it crosses the note.
        draw_band(c, cx - 1.5, 3.0, c0, yt, yb, c1, spec.with_alpha(235));
    }
}

/// Compact variant of the canonical playhead (mini head + glow + beam + shader sweep)
/// for smaller surfaces such as the Browser sample preview and Theme preview cards.
pub fn draw_compact(c: &mut Canvas, t: &Palette, x: f32, top_y: f32, bottom_y: f32, playing: bool, sweep_phase: f32) {
    let h = bottom_y - top_y;
    if h <= 0.0 {
        return;
    }
    let scale = c.scale();
    let cx = snap(x, scale);
    let y = snap(top_y, scale);
    let (head_top, head_mid, head_tip, spec, glow, rim, shadow) = resolved_colors(t);

    // Compact glow & beam.
    let intensity = if playing { 1.0_f32 } else { 0.72_f32 };
    for step in 1..=6 {
        let u = 1.0 - (step as f32 / 7.0);
        let a = (u * u * 95.0 * intensity).round().clamp(0.0, 255.0) as u8;
        c.fill_rect(Rect::new(cx - 0.5 - step as f32, top_y, 1.0, h), glow.with_alpha(a));
    }
    for step in 1..=3 {
        let u = 1.0 - (step as f32 / 4.0);
        let a = (u * u * 55.0 * intensity).round().clamp(0.0, 255.0) as u8;
        c.fill_rect(Rect::new(cx + 0.5 + (step - 1) as f32, top_y, 1.0, h), glow.with_alpha(a));
    }
    c.fill_rect(Rect::new(cx - 1.5, top_y, 1.0, h), shadow.with_alpha(70));
    c.fill_rect(Rect::new(cx + 0.5, top_y, 1.0, h), shadow.with_alpha(70));
    c.fill_rect_gradient(Rect::new(cx - 0.5, top_y, 1.5, h), head_top, head_tip, 0.0);

    // Shader sweep along the compact beam.
    let p = if playing { sweep_phase.rem_euclid(1.0) } else { 0.2 };
    let band_h = (h * 0.35).clamp(12.0, 48.0).min(h);
    let mid_y = (top_y + p * h).clamp(top_y, bottom_y);
    let y0 = (mid_y - band_h * 0.5).max(top_y);
    let y1 = (mid_y + band_h * 0.5).min(bottom_y);
    let peak = spec.with_alpha(if playing { 215 } else { 110 });
    let zero = spec.with_alpha(0);
    if mid_y > y0 + 0.5 {
        c.fill_rect_gradient(Rect::new(cx - 0.5, y0, 1.5, mid_y - y0), zero, peak, 0.0);
    }
    if y1 > mid_y + 0.5 {
        c.fill_rect_gradient(Rect::new(cx - 0.5, mid_y, 1.5, y1 - mid_y), peak, zero, 0.0);
    }

    // Compact downward head at the top edge.
    let head_w = if h >= 64.0 { 4.5 } else { 3.0 };
    let head_h = if h >= 64.0 { 6.5 } else { 4.2 };
    c.fill_polygon(
        &[(cx - head_w - 0.8, y), (cx + head_w + 0.8, y), (cx, y + head_h + 1.0)],
        rim,
    );
    c.fill_polygon(&[(cx - head_w, y + 0.6), (cx + head_w, y + 0.6), (cx, y + head_h)], head_mid);
    c.fill_rect(Rect::new(cx - head_w + 0.8, y + 0.6, (head_w - 0.8) * 2.0, 1.0), head_top);
}
