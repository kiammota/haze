// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::{Canvas, Color, Rect};

/// Draw a sampled series in normalized coordinates. Missing points break the
/// line, and values outside the vertical range are clipped to the plot.
pub fn plot_series(
    c: &mut Canvas,
    r: Rect,
    steps: usize,
    width: f32,
    color: Color,
    mut value: impl FnMut(usize) -> Option<f32>,
) {
    if r.is_empty() || steps < 2 {
        return;
    }
    c.push_clip(r);
    let mut previous = None;
    for i in 0..steps {
        let Some(y) = value(i).filter(|y| y.is_finite()) else {
            previous = None;
            continue;
        };
        let t = i as f32 / (steps - 1) as f32;
        let p = (r.x + r.w * t, r.bottom() - r.h * y);
        if let Some((x, y)) = previous {
            c.line(x, y, p.0, p.1, width, color);
        }
        previous = Some(p);
    }
    c.pop_clip();
}

/// Draw a continuous function in normalized coordinates, from bottom to top.
pub fn plot_curve(
    c: &mut Canvas,
    r: Rect,
    steps: usize,
    width: f32,
    color: Color,
    f: impl Fn(f32) -> f32,
) {
    plot_series(c, r, steps, width, color, |i| {
        Some(f(i as f32 / (steps - 1).max(1) as f32).clamp(0.0, 1.0))
    });
}

/// Draw dB values on a fixed vertical range.
pub fn spectrum_db(c: &mut Canvas, r: Rect, db: &[f32], floor: f32, ceiling: f32, color: Color) {
    if db.len() < 2 || !floor.is_finite() || !ceiling.is_finite() || ceiling <= floor {
        return;
    }
    plot_curve(c, r, db.len(), 1.5, color, |t| {
        let i = (t * (db.len() - 1) as f32).round() as usize;
        (db[i] - floor) / (ceiling - floor)
    });
}

/// Draw the min/max of each horizontal column, retaining transients when
/// many samples map to a pixel.
pub fn oscilloscope(c: &mut Canvas, r: Rect, samples: &[f32], color: Color) {
    if samples.is_empty() || r.is_empty() {
        return;
    }
    let columns = (r.w * c.scale).ceil().max(1.0) as usize;
    c.push_clip(r);
    for x in 0..columns {
        let a = (x * samples.len() / columns).min(samples.len() - 1);
        let b = (((x + 1) * samples.len()).div_ceil(columns)).clamp(a + 1, samples.len());
        let (lo, hi) = samples[a..b]
            .iter()
            .filter(|v| v.is_finite())
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
        if !lo.is_finite() || !hi.is_finite() {
            continue;
        }
        let px = r.x + r.w * (x as f32 + 0.5) / columns as f32;
        c.line(
            px,
            r.cy() - hi.clamp(-1.0, 1.0) * r.h * 0.5,
            px,
            r.cy() - lo.clamp(-1.0, 1.0) * r.h * 0.5,
            1.0 / c.scale,
            color,
        );
    }
    c.pop_clip();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_and_scopes_stay_inside_the_plot() {
        let mut canvas = Canvas::new(80, 80, 1.0).unwrap();
        let black = Color::rgb(0x000000);
        let white = Color::rgb(0xffffff);
        canvas.clear(black);
        let r = Rect::new(20.0, 20.0, 40.0, 40.0);
        plot_curve(&mut canvas, r, 33, 3.0, white, |t| t);
        oscilloscope(&mut canvas, r, &[-1.0, 1.0, 0.0, 0.5], white);
        let pixels = canvas.pixmap.pixels();
        assert!(pixels.iter().any(|p| p.red() > 0));
        for y in 0..80 {
            for x in 0..80 {
                if !(20..60).contains(&x) || !(20..60).contains(&y) {
                    assert_eq!(pixels[y * 80 + x].red(), 0, "{x}, {y}");
                }
            }
        }
    }
}
