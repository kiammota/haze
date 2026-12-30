// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Recent stereo peaks scroll down from the top.
pub(super) fn wave(ui: &mut Ui, s: &State, n: u16, r: Rect) -> bool {
    let Some(w) = s.mixer.waves.get(usize::from(n)) else {
        return false;
    };
    let m = &s.mixer;
    use meters::k;
    let yellow = 10.0_f32.powf(m.meter_cfg.v[k::YELLOW_DB] / 20.0);
    let red = 10.0_f32.powf(m.meter_cfg.v[k::RED_DB].max(m.meter_cfg.v[k::YELLOW_DB]) / 20.0);
    let points = wave_outline(r, w, &m.wave_ends, m.wave_cursor, m.wave_rate);
    let visible = points.len() >= 4 && points.iter().any(|&(x, _)| (x - r.cx()).abs() > 0.01);
    if visible {
        paint_wave_zones(
            ui.c,
            r,
            &points,
            wave_level(yellow),
            wave_level(red),
            ui.t.meter_low,
            ui.t.meter_high,
            ui.t.meter_clip,
        );
    }
    visible
}

/// Map the peak amplitude from -48..0 dBFS to the full half-width of the meter.
fn wave_level(peak: f32) -> f32 {
    if peak <= 0.0 {
        0.0
    } else {
        ((20.0 * peak.log10() + 48.0) / 48.0).clamp(0.0, 1.0)
    }
}

/// Colour only the portions outside each amplitude threshold.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_wave_zones(
    canvas: &mut ui::Canvas,
    r: Rect,
    points: &[(f32, f32)],
    yellow: f32,
    red: f32,
    green_color: Color,
    yellow_color: Color,
    red_color: Color,
) {
    canvas.fill_polygon(points, green_color);
    for (threshold, color) in [(yellow, yellow_color), (red, red_color)] {
        let half_width = threshold.clamp(0.0, 1.0) * r.w * 0.5;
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

/// Draw the peak magnitude of every audio slice overlapping each pixel row.
pub(super) fn wave_outline(
    r: Rect,
    wave: &std::collections::VecDeque<[f32; 2]>,
    ends: &std::collections::VecDeque<u64>,
    cursor: f64,
    rate: u32,
) -> Vec<(f32, f32)> {
    let count = r.h.max(0.0).floor() as usize;
    if count == 0 || r.w <= 0.0 || rate == 0 || wave.is_empty() || wave.len() != ends.len() {
        return Vec::new();
    }
    let bin = f64::from((rate / 1000).max(1));
    let frames_per_row = f64::from(rate) * crate::mixer::WAVE_SECONDS / count as f64;
    let mut left = Vec::with_capacity(count + 1);
    let mut right = Vec::with_capacity(count + 1);
    for row in 0..count {
        let newer = cursor - row as f64 * frames_per_row;
        let older = newer - frames_per_row;
        let first = ends.partition_point(|&end| end as f64 <= older);
        let last = ends.partition_point(|&end| end as f64 - bin < newer);
        let mut peak = [f32::INFINITY, f32::NEG_INFINITY];
        for sample in wave.iter().take(last).skip(first) {
            peak[0] = peak[0].min(sample[0]);
            peak[1] = peak[1].max(sample[1]);
        }
        if first == last {
            peak = [0.0; 2];
        }
        let y = r.y + row as f32;
        // Use the largest absolute sample, including one-sided transients, on both sides.
        let width = wave_level(peak[0].abs().max(peak[1].abs())) * r.w * 0.5;
        left.push((r.cx() - width, y));
        right.push((r.cx() + width, y));
    }
    left.push((left.last().unwrap().0, r.bottom()));
    right.push((right.last().unwrap().0, r.bottom()));
    left.extend(right.into_iter().rev());
    left
}

/// One meter bar. Colours follow the configured height thresholds, with a gradient in each zone.
/// `ys` maps a level to y, and `bottom` is the bar's foot.
#[allow(clippy::too_many_arguments)]
/// Quiet divisions keep an idle meter readable and remain visible over its level bars.
pub(super) fn meter_grid(ui: &mut Ui, r: Rect, ys: &dyn Fn(f32) -> f32, floor: f32) {
    let ink = ui.t.sunken_dark.mix(ui.t.text_faint, 0.22);
    for db in [
        0.0, -3.0, -6.0, -12.0, -18.0, -24.0, -30.0, -36.0, -42.0, -48.0,
    ] {
        if db <= floor {
            continue;
        }
        let y = ys(db).round();
        if y >= r.y && y < r.bottom() {
            ui.c.fill_rect(Rect::new(r.x, y, r.w, 1.0), ink);
        }
    }
}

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
    // The shared meter colours form each zone's gradient.
    let green = (t.meter_low, t.meter_low.shade(0.1));
    let yellow = (t.meter_high, t.meter_high.shade(0.1));
    let red = (t.meter_clip, t.meter_clip);
    let y_yel = ys(cfg.v[k::YELLOW_DB]);
    let y_red = ys(cfg.v[k::RED_DB].max(cfg.v[k::YELLOW_DB]));
    if db > meters::SILENT {
        let top = ys(db).min(bottom);
        for (z0, z1, (ct, cb)) in [
            (y_yel, bottom, green),
            (y_red, y_yel, yellow),
            (full_top, y_red, red),
        ] {
            let (a, b) = (top.max(z0), z1.min(bottom));
            if b - a < 0.5 {
                continue;
            }
            // Colours at a and b along the zone's gradient (scaled by the gradient setting).
            let at = |y: f32| ct.mix(ct.mix(cb, grad), (y - z0) / (z1 - z0).max(1.0));
            let (ca, cb2) = (at(a), at(b));
            let r = Rect::new(x, a, w, b - a);
            ui.c.fill_rect_gradient(r, ca, cb2, 0.0);
            if w >= 4.0 {
                let hl = |c: Color| c.shade(0.04);
                ui.c.fill_rect_gradient(Rect::new(x + 1.0, a, 1.0, b - a), hl(ca), hl(cb2), 0.0);
                ui.c.fill_rect_gradient(
                    Rect::new(x + w - 2.0, a, 1.0, b - a),
                    hl(ca),
                    hl(cb2),
                    0.0,
                );
                ui.c.fill_rect_gradient(
                    Rect::new(x, a, 1.0, b - a),
                    ca.shade(edge - 1.0),
                    cb2.shade(edge - 1.0),
                    0.0,
                );
                ui.c.fill_rect_gradient(
                    Rect::new(x + w - 1.0, a, 1.0, b - a),
                    ca.shade(edge - 1.0),
                    cb2.shade(edge - 1.0),
                    0.0,
                );
            }
        }
        if cfg.v[k::CAP] >= 0.5 && top - 1.0 > full_top {
            ui.c.fill_rect(Rect::new(x, top - 1.0, w, 1.0), ui.t.sunken_dark);
        }
    }
    if cfg.v[k::HOLD_ON] >= 0.5 && hold > meters::SILENT {
        let y = ys(hold).min(bottom - hold_h);
        let c = if hold > 0.0 {
            t.meter_clip
        } else {
            t.meter_high
        };
        ui.c.fill_rect(Rect::new(x, y, w, hold_h), c);
        if w >= 4.0 {
            ui.c.fill_rect(Rect::new(x, y, 1.0, hold_h), c.shade(edge - 1.0));
            ui.c.fill_rect(Rect::new(x + w - 1.0, y, 1.0, hold_h), c.shade(edge - 1.0));
        }
    }
    // Persistent clipping indicator driven by real engine peak hold (> 0 dBFS).
    if hold > 0.0 {
        let cy = full_top.max(bottom - 1000.0);
        ui.c.fill_rect(Rect::new(x, cy, w, 3.0), t.meter_clip);
    }
}
