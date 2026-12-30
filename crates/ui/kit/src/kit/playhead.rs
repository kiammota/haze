// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Canonical playhead asset shared by every timeline and preview in the UI.
//!
//! Draws a crisp FL Studio-style playhead: a bevelled downward-pointing amber-gold head,
//! a razor-thin 1 px bright leading edge with a hard right cutoff, an asymmetrical warm
//! amber-orange trailing glow strictly to the left, and a subtle luminous sweep driven
//! deterministically by playback position.

use theme::design::PlayheadPalette;
use theme::{Color, Palette};

use crate::{Canvas, Rect};

/// Left horizontal damage margin (logical px) required to repaint the trailing glow and head cleanly.
pub const DAMAGE_LEFT: f32 = 16.0;
/// Right horizontal damage margin (logical px) required to repaint the head cleanly.
pub const DAMAGE_RIGHT: f32 = 10.0;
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

/// Move a narrow rectangle continuously between device pixels. Only the edge
/// columns need fractional coverage; the canvas still draws pixel-aligned fills.
fn fill_moving_rect(c: &mut Canvas, r: Rect, top: Color, bottom: Color) {
    let scale = c.scale();
    let left = r.x * scale;
    let right = r.right() * scale;
    for x in left.floor() as i32..right.ceil() as i32 {
        let coverage = (right.min(x as f32 + 1.0) - left.max(x as f32)).clamp(0.0, 1.0);
        if coverage <= 0.0 {
            continue;
        }
        let fade = |color: Color| color.with_alpha((f32::from(color.a) * coverage).round() as u8);
        let column = Rect::new(x as f32 / scale, r.y, 1.0 / scale, r.h);
        if top == bottom {
            c.fill_rect(column, fade(top));
        } else {
            c.fill_rect_gradient(column, fade(top), fade(bottom), 0.0);
        }
    }
}

const TRAIL_LEFT: i32 = 11;

/// Integrate neighboring trail bands into each device pixel before blending.
fn draw_moving_trail(c: &mut Canvas, x: f32, y: f32, h: f32, bands: &[Color; TRAIL_LEFT as usize]) {
    let scale = c.scale();
    let left = (x - TRAIL_LEFT as f32) * scale;
    let right = x * scale;
    for pixel in left.floor() as i32..right.ceil() as i32 {
        let mut alpha = 0.0;
        let mut rgb = [0.0; 3];
        for (i, color) in bands.iter().enumerate() {
            let band_right = (x - i as f32) * scale;
            let band_left = (x - i as f32 - 1.0) * scale;
            let coverage =
                (band_right.min(pixel as f32 + 1.0) - band_left.max(pixel as f32)).max(0.0);
            let weight = coverage * f32::from(color.a);
            alpha += weight;
            for (sum, channel) in rgb.iter_mut().zip([color.r, color.g, color.b]) {
                *sum += weight * f32::from(channel);
            }
        }
        if alpha > 0.0 {
            let channel = |i: usize| (rgb[i] / alpha).round() as u8;
            let color = Color {
                r: channel(0),
                g: channel(1),
                b: channel(2),
                a: alpha.round() as u8,
            };
            c.fill_rect(Rect::new(pixel as f32 / scale, y, 1.0 / scale, h), color);
        }
    }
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

/// Draws the canonical downward-pointing playhead head in a time ruler, aligned to the 1 px line at `x`.
pub fn draw_head(c: &mut Canvas, t: &Palette, x: f32, top_y: f32, active: bool) {
    let scale = c.scale();
    let cx = if active {
        x + 0.5
    } else {
        snap(x, scale) + 0.5
    };
    let y = snap(top_y, scale);
    let (head_top, head_mid, head_tip, spec, _glow, rim, shadow) = resolved_colors(t);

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
    let body_low = if active {
        head_tip
    } else {
        head_tip.shade(-0.08)
    };
    c.fill_polygon(&lower_poly, body_low);

    // Mid body (warm amber-gold).
    let mid_poly = [
        (cx - 5.2, y + 1.0),
        (cx + 5.2, y + 1.0),
        (cx + 5.2, y + 3.0),
        (cx, y + 7.6),
        (cx - 5.2, y + 3.0),
    ];
    let body_mid = if active {
        head_mid
    } else {
        head_mid.shade(-0.06)
    };
    c.fill_polygon(&mid_poly, body_mid);

    // Bright upper crown highlight.
    let top_poly = [
        (cx - 4.8, y + 1.0),
        (cx + 4.8, y + 1.0),
        (cx + 4.2, y + 3.0),
        (cx, y + 4.8),
        (cx - 4.2, y + 3.0),
    ];
    let body_top = if active {
        head_top
    } else {
        head_top.shade(-0.06)
    };
    c.fill_polygon(&top_poly, body_top);

    // Specular glint along the top edge.
    c.fill_rect(
        Rect::new(cx - 4.4, y + 1.0, 8.8, 1.0),
        spec.with_alpha(if active { 220 } else { 145 }),
    );
}

/// Draws the canonical vertical playhead beam from `top_y` to `bottom_y` at `x`:
/// a razor-thin 1 px bright pale-gold leading edge with a hard right cutoff and
/// an asymmetrical warm amber-orange trailing glow strictly to the left (FL Studio style).
pub fn draw_line(
    c: &mut Canvas,
    t: &Palette,
    x: f32,
    top_y: f32,
    bottom_y: f32,
    playing: bool,
    sweep_phase: f32,
) {
    let h = bottom_y - top_y;
    if h <= 0.0 {
        return;
    }
    let scale = c.scale();
    let cx = if playing { x } else { snap(x, scale) };
    let (head_top, head_mid, head_tip, spec, glow, _rim, _shadow) = resolved_colors(t);
    let intensity = if playing { 1.0_f32 } else { 0.78_f32 };

    // 1. Asymmetrical warm amber trailing glow ONLY on the left side of the leading edge.
    // Zero glow and zero dark border on the right side for a razor-sharp FL Studio leading edge.
    let bands = std::array::from_fn(|i| {
        let u = 1.0 - i as f32 / TRAIL_LEFT as f32;
        let falloff = u.powf(1.45);
        let alpha = (falloff * 142.0 * intensity).round().clamp(0.0, 255.0) as u8;
        glow.mix(head_tip, (1.0 - u) * 0.45).with_alpha(alpha)
    });
    if playing {
        draw_moving_trail(c, cx, top_y, h, &bands);
    } else {
        for (i, color) in bands.into_iter().enumerate() {
            c.fill_rect(Rect::new(cx - (i + 1) as f32, top_y, 1.0, h), color);
        }
    }

    // 2. Razor-thin 1 px bright warm pale-gold leading line right at `cx`.
    let core_top = if playing {
        head_top.mix(spec, 0.36).with_alpha(240)
    } else {
        head_mid.mix(spec, 0.24).with_alpha(215)
    };
    let core_bot = if playing {
        head_mid.mix(spec, 0.26).with_alpha(232)
    } else {
        head_mid.mix(head_tip, 0.25).with_alpha(200)
    };
    if playing {
        fill_moving_rect(c, Rect::new(cx, top_y, 1.0, h), core_top, core_bot);
    } else {
        c.fill_rect_gradient(Rect::new(cx, top_y, 1.0, h), core_top, core_bot, 0.0);
    }

    // 3. Subtle luminous vertical sweep strictly confined to the 1 px edge and left trail.
    let p = if playing {
        sweep_phase.rem_euclid(1.0)
    } else {
        0.12
    };
    let band_h = (h * 0.26).clamp(28.0, 150.0).min(h);
    let half_band = band_h * 0.5;
    let center_y = top_y + p * h;

    let y0 = (center_y - half_band).max(top_y);
    let y_mid = center_y.clamp(top_y, bottom_y);
    let y1 = (center_y + half_band).min(bottom_y);

    let peak_core = spec.with_alpha(if playing { 115 } else { 45 });
    let peak_trail = head_top.with_alpha(if playing { 34 } else { 14 });
    let zero_core = spec.with_alpha(0);
    let zero_trail = head_top.with_alpha(0);

    let mut sweep = |rect, top, bottom| {
        if playing {
            fill_moving_rect(c, rect, top, bottom);
        } else {
            c.fill_rect_gradient(rect, top, bottom, 0.0);
        }
    };
    if y_mid > y0 + 0.5 {
        sweep(
            Rect::new(cx - 4.0, y0, 4.0, y_mid - y0),
            zero_trail,
            peak_trail,
        );
        sweep(Rect::new(cx, y0, 1.0, y_mid - y0), zero_core, peak_core);
    }
    if y1 > y_mid + 0.5 {
        sweep(
            Rect::new(cx - 4.0, y_mid, 4.0, y1 - y_mid),
            peak_trail,
            zero_trail,
        );
        sweep(Rect::new(cx, y_mid, 1.0, y1 - y_mid), peak_core, zero_core);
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

    let draw_band =
        |c: &mut Canvas, rx: f32, rw: f32, y0: f32, yt: f32, yb: f32, y1: f32, col: Color| {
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

        // Directional golden bloom biased to the trailing side, keeping the 1 px leading edge sharp.
        draw_band(c, cx - 9.0, 10.0, o0, yt, yb, o1, glow.with_alpha(44));
        draw_band(c, cx - 5.0, 6.0, m0, yt, yb, m1, head_top.with_alpha(82));
        draw_band(c, cx - 2.0, 3.0, m0, yt, yb, m1, head_top.with_alpha(132));
        // Hot luminous 1 px core right on the playhead leading edge where it crosses the note.
        draw_band(c, cx, 1.0, c0, yt, yb, c1, spec.with_alpha(240));
    }
}

/// Compact variant of the canonical playhead (mini head + left trail + 1 px edge)
/// for smaller surfaces such as the Browser sample preview and Theme preview cards.
pub fn draw_compact(
    c: &mut Canvas,
    t: &Palette,
    x: f32,
    top_y: f32,
    bottom_y: f32,
    playing: bool,
    sweep_phase: f32,
) {
    let h = bottom_y - top_y;
    if h <= 0.0 {
        return;
    }
    let scale = c.scale();
    let cx = snap(x, scale);
    let y = snap(top_y, scale);
    let (head_top, head_mid, head_tip, spec, glow, rim, _shadow) = resolved_colors(t);

    // Compact asymmetrical left trail + 1 px crisp leading edge.
    let intensity = if playing { 1.0_f32 } else { 0.78_f32 };
    const COMPACT_TRAIL: i32 = 7;
    for step in 1..=COMPACT_TRAIL {
        let u = 1.0 - ((step - 1) as f32 / COMPACT_TRAIL as f32);
        let a = (u.powf(1.45) * 128.0 * intensity).round().clamp(0.0, 255.0) as u8;
        if a > 0 {
            let col = glow.mix(head_tip, (1.0 - u) * 0.45).with_alpha(a);
            c.fill_rect(Rect::new(cx - step as f32, top_y, 1.0, h), col);
        }
    }
    c.fill_rect_gradient(
        Rect::new(cx, top_y, 1.0, h),
        head_top.mix(spec, 0.34).with_alpha(238),
        head_mid.mix(spec, 0.22).with_alpha(225),
        0.0,
    );

    // Subtle sweep along the 1 px compact leading edge.
    let p = if playing {
        sweep_phase.rem_euclid(1.0)
    } else {
        0.2
    };
    let band_h = (h * 0.35).clamp(12.0, 48.0).min(h);
    let mid_y = (top_y + p * h).clamp(top_y, bottom_y);
    let y0 = (mid_y - band_h * 0.5).max(top_y);
    let y1 = (mid_y + band_h * 0.5).min(bottom_y);
    let peak = spec.with_alpha(if playing { 110 } else { 45 });
    let zero = spec.with_alpha(0);
    if mid_y > y0 + 0.5 {
        c.fill_rect_gradient(Rect::new(cx, y0, 1.0, mid_y - y0), zero, peak, 0.0);
    }
    if y1 > mid_y + 0.5 {
        c.fill_rect_gradient(Rect::new(cx, mid_y, 1.0, y1 - mid_y), peak, zero, 0.0);
    }

    // Compact downward head at the top edge aligned to the 1 px line.
    let hx = cx + 0.5;
    let head_w = if h >= 64.0 { 4.5 } else { 3.0 };
    let head_h = if h >= 64.0 { 6.5 } else { 4.2 };
    c.fill_polygon(
        &[
            (hx - head_w - 0.8, y),
            (hx + head_w + 0.8, y),
            (hx, y + head_h + 1.0),
        ],
        rim,
    );
    c.fill_polygon(
        &[
            (hx - head_w, y + 0.6),
            (hx + head_w, y + 0.6),
            (hx, y + head_h),
        ],
        head_mid,
    );
    c.fill_rect(
        Rect::new(hx - head_w + 0.8, y + 0.6, (head_w - 0.8) * 2.0, 1.0),
        head_top,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_rect_preserves_fractional_pixel_coverage() {
        let mut canvas = Canvas::new(40, 20, 1.0).unwrap();
        let color = Color::rgb(0xffffff);
        fill_moving_rect(&mut canvas, Rect::new(10.25, 2.0, 1.0, 10.0), color, color);
        let alpha = |x| canvas.pixmap.pixel(x, 5).unwrap().alpha();
        assert!((i16::from(alpha(10)) - 191).abs() <= 1);
        assert!((i16::from(alpha(11)) - 64).abs() <= 1);
        assert_eq!(alpha(9), 0);
        assert_eq!(alpha(12), 0);
    }

    #[test]
    fn playback_line_changes_between_device_pixels() {
        for scale in [1.0, 1.5, 2.0] {
            let mut a = Canvas::new(100, 80, scale).unwrap();
            let mut b = Canvas::new(100, 80, scale).unwrap();
            let palette = Palette::default();
            draw_line(&mut a, &palette, 25.05, 2.0, 35.0, true, 0.25);
            draw_line(&mut b, &palette, 25.35, 2.0, 35.0, true, 0.25);
            assert_ne!(a.pixmap.data(), b.pixmap.data(), "scale {scale}");
        }
    }

    #[test]
    fn moving_trail_keeps_its_brightness_between_pixels() {
        let bands = std::array::from_fn(|i| Color::rgb(0xffffff).with_alpha(140 - i as u8 * 10));
        let brightness = |x| {
            let mut canvas = Canvas::new(40, 10, 1.0).unwrap();
            draw_moving_trail(&mut canvas, x, 0.0, 10.0, &bands);
            (0..40)
                .map(|px| u32::from(canvas.pixmap.pixel(px, 5).unwrap().alpha()))
                .sum::<u32>()
        };
        let aligned = brightness(25.0);
        for x in [25.25, 25.5, 25.75] {
            assert!(aligned.abs_diff(brightness(x)) <= 5, "brightness at {x}");
        }
    }
}
