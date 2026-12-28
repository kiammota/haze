// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u32;
    Color::rgb(ch(a.r, b.r) << 16 | ch(a.g, b.g) << 8 | ch(a.b, b.b))
}

fn shade(c: Color, k: f32) -> Color {
    mix(Color::rgb(0), c, k)
}

/// Recent stereo peaks scroll down from the top.
pub(super) fn wave(ui: &mut Ui, s: &State, n: u16, r: Rect) {
    let Some(w) = s.mixer.waves.get(usize::from(n)) else { return };
    let m = &s.mixer;
    use meters::k;
    let yellow = 10.0_f32.powf(m.meter_cfg.v[k::YELLOW_DB] / 20.0);
    let red = 10.0_f32.powf(m.meter_cfg.v[k::RED_DB].max(m.meter_cfg.v[k::YELLOW_DB]) / 20.0);
    // Leave room beyond the red threshold so that over-range peaks remain visible.
    let limit = 1.25 * red.max(1.0);
    let points = wave_outline(r, w, &m.wave_ends, m.wave_cursor, m.wave_rate, limit);
    if points.len() >= 4 {
        paint_wave_zones(ui.c, r, &points, limit, yellow, red, ui.t.a(0xa0db40), ui.t.h(0xeec757), ui.t.meter_clip);
    }
}

/// Colour only the portions outside each amplitude threshold.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_wave_zones(
    canvas: &mut ui::Canvas,
    r: Rect,
    points: &[(f32, f32)],
    limit: f32,
    yellow: f32,
    red: f32,
    green_color: Color,
    yellow_color: Color,
    red_color: Color,
) {
    canvas.fill_polygon(points, green_color);
    for (threshold, color) in [(yellow, yellow_color), (red, red_color)] {
        let half_width = (threshold / limit).clamp(0.0, 1.0) * r.w * 0.5;
        let edge = r.w * 0.5 - half_width;
        if edge <= 0.0 {
            continue;
        }
        for x in [r.x, r.right() - edge] {
            canvas.push_clip(Rect::new(x, r.y, edge, r.h));
            canvas.fill_polygon(points, color);
            canvas.pop_clip();
        }
    }
}

/// A centered silhouette over a fixed audio-time window. Interpolate between bins and retain peaks
/// whose centers fall within a pixel, even when the view is too short to show every bin.
pub(super) fn wave_outline(
    r: Rect,
    wave: &std::collections::VecDeque<[f32; 2]>,
    ends: &std::collections::VecDeque<u64>,
    cursor: f64,
    rate: u32,
    limit: f32,
) -> Vec<(f32, f32)> {
    let count = r.h.max(0.0).floor() as usize;
    if count == 0 || r.w <= 0.0 || rate == 0 || limit <= 0.0 || wave.is_empty() || wave.len() != ends.len() {
        return Vec::new();
    }
    let bin = f64::from((rate / 100).max(1));
    let frames_per_row = f64::from(rate) * crate::mixer::WAVE_SECONDS / count as f64;
    let amplitude = |i: usize| wave[i][0].max(wave[i][1]);
    let center = |i: usize| ends[i] as f64 - bin * 0.5;
    let sample = |t: f64| {
        let i = ends.partition_point(|&end| (end as f64 - bin * 0.5) < t);
        if i == 0 {
            return amplitude(0) * (1.0 - ((center(0) - t) / bin).clamp(0.0, 1.0)) as f32;
        }
        if i == ends.len() {
            let j = i - 1;
            return amplitude(j) * (1.0 - ((t - center(j) - bin * 0.5) / bin).clamp(0.0, 1.0)) as f32;
        }
        let a = center(i - 1);
        let b = center(i);
        if b - a > bin * 1.5 {
            let left = amplitude(i - 1) * (1.0 - ((t - a) / bin).clamp(0.0, 1.0)) as f32;
            let right = amplitude(i) * (1.0 - ((b - t) / bin).clamp(0.0, 1.0)) as f32;
            return left.max(right);
        }
        let mix = ((t - a) / (b - a).max(1.0)) as f32;
        amplitude(i - 1) * (1.0 - mix) + amplitude(i) * mix
    };
    let mut left = Vec::with_capacity(count + 1);
    let mut right = Vec::with_capacity(count + 1);
    for row in 0..count {
        let newer = cursor - row as f64 * frames_per_row;
        let older = newer - frames_per_row;
        let mut peak = sample((newer + older) * 0.5);
        let first = ends.partition_point(|&end| (end as f64 - bin * 0.5) < older);
        let last = ends.partition_point(|&end| (end as f64 - bin * 0.5) < newer);
        for i in first..last {
            peak = peak.max(amplitude(i));
        }
        let dx = (peak / limit).clamp(0.0, 1.0) * r.w * 0.5;
        let y = r.y + row as f32;
        left.push((r.cx() - dx, y));
        right.push((r.cx() + dx, y));
    }
    let (l, rr) = (*left.last().unwrap(), *right.last().unwrap());
    let bottom = (l.1 + 1.0).min(r.bottom());
    left.push((l.0, bottom));
    right.push((rr.0, bottom));
    left.extend(right.into_iter().rev());
    left
}

/// One meter bar. Colours follow the configured height thresholds, with a gradient in each zone.
/// `ys` maps a level to y, and `bottom` is the bar's foot.
#[allow(clippy::too_many_arguments)]
pub(super) fn meter_bar(
    ui: &mut Ui,
    area: (f32, f32, f32),
    db: f32,
    hold: f32,
    cfg: &meters::Settings,
    hold_h: f32,
    ys: &dyn Fn(f32) -> f32,
) {
    use meters::k;
    let (x, w, bottom) = area;
    let t = ui.t;
    let full_top = ys(12.0);
    let grad = cfg.v[k::GRADIENT];
    let edge = cfg.v[k::EDGE];
    // Zone colours at the zone's top and bottom (measured 0xa0db40 / 0xb6db4d, 0xeec757 / 0xfac050).
    let green = (ui.t.a(0xa0db40), ui.t.a(0xb6db4d));
    let yellow = (ui.t.h(0xeec757), ui.t.h(0xfac050));
    let red = (t.meter_clip, t.meter_clip);
    let y_yel = ys(cfg.v[k::YELLOW_DB]);
    let y_red = ys(cfg.v[k::RED_DB].max(cfg.v[k::YELLOW_DB]));
    if db > meters::SILENT {
        let top = ys(db).min(bottom);
        for (z0, z1, (ct, cb)) in [(y_yel, bottom, green), (y_red, y_yel, yellow), (full_top, y_red, red)] {
            let (a, b) = (top.max(z0), z1.min(bottom));
            if b - a < 0.5 {
                continue;
            }
            // Colours at a and b along the zone's gradient (scaled by the gradient setting).
            let at = |y: f32| mix(ct, mix(ct, cb, grad), (y - z0) / (z1 - z0).max(1.0));
            let (ca, cb2) = (at(a), at(b));
            let r = Rect::new(x, a, w, b - a);
            ui.c.fill_rect_gradient(r, ca, cb2, 0.0);
            if w >= 4.0 {
                let hl = |c: Color| mix(c, Color::rgb(0xffffff), 0.04);
                ui.c.fill_rect_gradient(Rect::new(x + 1.0, a, 1.0, b - a), hl(ca), hl(cb2), 0.0);
                ui.c.fill_rect_gradient(Rect::new(x + w - 2.0, a, 1.0, b - a), hl(ca), hl(cb2), 0.0);
                ui.c.fill_rect_gradient(Rect::new(x, a, 1.0, b - a), shade(ca, edge), shade(cb2, edge), 0.0);
                ui.c.fill_rect_gradient(Rect::new(x + w - 1.0, a, 1.0, b - a), shade(ca, edge), shade(cb2, edge), 0.0);
            }
        }
        if cfg.v[k::CAP] >= 0.5 && top - 1.0 > full_top {
            ui.c.fill_rect(Rect::new(x, top - 1.0, w, 1.0), ui.t.s(0x181c1e));
        }
    }
    if cfg.v[k::HOLD_ON] >= 0.5 && hold > meters::SILENT {
        let y = ys(hold).min(bottom - hold_h);
        let c = if hold > 0.0 { t.meter_clip } else { ui.t.h(0xe16e2f) };
        ui.c.fill_rect(Rect::new(x, y, w, hold_h), c);
        if w >= 4.0 {
            ui.c.fill_rect(Rect::new(x, y, 1.0, hold_h), shade(c, edge));
            ui.c.fill_rect(Rect::new(x + w - 1.0, y, 1.0, hold_h), shade(c, edge));
        }
    }
    // Persistent clipping indicator driven by real engine peak hold (> 0 dBFS).
    if hold > 0.0 {
        let cy = full_top.max(bottom - 1000.0);
        ui.c.fill_rect(Rect::new(x, cy, w, 3.0), t.meter_clip);
    }
}
