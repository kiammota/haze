// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared rendering of Channel Rack and Playlist activity indicators.

use ui::{Color, Rect};
use crate::activity::ActivityMode;

/// Draw an activity indicator using the application-wide display style.
pub(crate) fn paint(
    c: &mut ui::Canvas,
    t: &theme::Palette,
    r: Rect,
    mode: ActivityMode,
    level: f32,
    peak: f32,
    base: Color,
) {
    match mode {
        ActivityMode::PeakMeter => paint_track_meter(c, t, r, level, peak, base),
        ActivityMode::ActivityLight => {
            paint_activity(c, r, level.clamp(0.0, 1.0).sqrt(), base, t.led(0xb6dcff))
        }
    }
}

/// Maps a linear audio amplitude to a perceptual 0..1 meter height (-48 dB .. +3 dB).
fn track_meter_norm(amp: f32) -> f32 {
    if amp <= 1e-4 {
        return 0.0;
    }
    let db = 20.0 * amp.log10();
    ((db + 48.0) / 51.0).clamp(0.0, 1.0)
}

/// Recessed trough for a meter or activity light.
fn paint_meter_trough(c: &mut ui::Canvas, r: Rect, base: Color) -> Rect {
    let border = base.shade(-0.34).mix(Color::rgb(0x111517), 0.6);
    let trough = base.shade(-0.42).mix(Color::rgb(0x161a1d), 0.72);
    c.fill_rect(r, border);
    let inner = Rect::new(
        r.x + 1.0,
        r.y + 1.0,
        (r.w - 2.0).max(0.0),
        (r.h - 2.0).max(0.0),
    );
    if inner.w > 0.0 && inner.h > 0.0 {
        c.fill_rect(inner, trough);
    }
    inner
}

/// Full-height activity light inside the trough.
pub(crate) fn paint_activity(c: &mut ui::Canvas, r: Rect, level: f32, base: Color, lit: Color) {
    let inner = paint_meter_trough(c, r, base);
    let level = level.clamp(0.0, 1.0);
    if level <= 0.001 || inner.w <= 0.0 || inner.h <= 0.0 {
        return;
    }
    let glow = base
        .shade(-0.25)
        .mix(lit, (0.35 + 0.65 * level).clamp(0.0, 1.0));
    let top_col = glow.mix(Color::rgb(0xffffff), level.powi(2) * 0.45);
    let bot_col = glow
        .shade(-0.08)
        .mix(Color::rgb(0xffffff), level.powi(3) * 0.25);
    c.fill_rect_gradient(inner, top_col, bot_col, 0.0);
    if inner.w >= 4.0 {
        let core = Rect::new(inner.x + 1.0, inner.y, inner.w - 2.0, inner.h);
        c.fill_rect(
            core,
            Color::rgb(0xffffff).with_alpha((level * 70.0).round() as u8),
        );
    }
}

/// FL Studio-style vertical volume/peak meter with floating peak-hold line.
fn paint_track_meter(
    c: &mut ui::Canvas,
    t: &theme::Palette,
    r: Rect,
    level: f32,
    peak: f32,
    base: Color,
) {
    let inner = paint_meter_trough(c, r, base);
    if inner.w <= 0.0 || inner.h <= 0.0 {
        return;
    }
    let norm = track_meter_norm(level);
    let peak_norm = track_meter_norm(peak);
    if norm > 0.005 {
        let bar_h = (inner.h * norm).clamp(1.0, inner.h);
        let bar_top = inner.bottom() - bar_h;
        let y_yel = inner.bottom() - inner.h * 0.78;
        let y_red = inner.bottom() - inner.h * 0.94;
        let green = (t.a(0xa0db40), t.a(0x88c838));
        let yellow = (t.h(0xfac050), t.h(0xeec757));
        let red = (t.meter_clip, t.meter_clip);
        for (z0, z1, (ct, cb)) in [
            (y_yel, inner.bottom(), green),
            (y_red, y_yel, yellow),
            (inner.y, y_red, red),
        ] {
            let a = bar_top.max(z0);
            let b = z1.min(inner.bottom());
            if b - a < 0.5 {
                continue;
            }
            c.fill_rect_gradient(Rect::new(inner.x, a, inner.w, b - a), ct, cb, 0.0);
        }
        if inner.w >= 4.0 {
            c.fill_rect(
                Rect::new(inner.x + 1.0, bar_top, 1.0, bar_h),
                Color::rgb(0xffffff).with_alpha(38),
            );
        }
    }
    if peak_norm > 0.01 {
        let hold_h = 1.5_f32.min(inner.h);
        let py = (inner.bottom() - inner.h * peak_norm).clamp(inner.y, inner.bottom() - hold_h);
        let hold_col = if peak >= 1.0 {
            t.meter_clip
        } else if peak_norm >= 0.78 {
            t.h(0xf5b864)
        } else {
            t.a(0xc8f278).mix(Color::rgb(0xffffff), 0.25)
        };
        c.fill_rect(Rect::new(inner.x, py, inner.w, hold_h), hold_col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_indicator_sizes_support_the_same_modes() {
        let palette = theme::Palette::default();
        for rect in [
            Rect::new(2.0, 2.0, 6.0, 22.0),
            Rect::new(2.0, 2.0, 9.0, 60.0),
        ] {
            let render = |mode, level| {
                let mut canvas = ui::Canvas::new(16, 64, 1.0).unwrap();
                paint(
                    &mut canvas,
                    &palette,
                    rect,
                    mode,
                    level,
                    level,
                    Color::rgb(0x30383c),
                );
                canvas.pixmap.data().to_vec()
            };
            let idle = render(ActivityMode::ActivityLight, 0.0);
            let light = render(ActivityMode::ActivityLight, 0.5);
            let meter = render(ActivityMode::PeakMeter, 0.5);
            assert_ne!(idle, light);
            assert_ne!(light, meter);
        }
    }
}
