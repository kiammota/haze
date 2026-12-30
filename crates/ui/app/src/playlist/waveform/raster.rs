// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::cell::RefCell;

use ui::{Canvas, Color, Rect, WaveColumn};

use super::peaks::Peak;

thread_local! {
    static WAVE_COLS: RefCell<Vec<WaveColumn>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn draw(
    canvas: &mut Canvas,
    peaks: &[Peak],
    body: Rect,
    bounds: Rect,
    gain: impl Fn(f64) -> f64,
    colour: Color,
    mut colours: Option<&mut dyn FnMut(f64) -> Color>,
) {
    let (Some(first), Some(last)) = (peaks.first(), peaks.last()) else {
        return;
    };
    canvas.push_clip(bounds);
    let scale = f64::from(canvas.scale.max(1.0));
    let pixel = 1.0 / scale;
    let mid = f64::from(body.y) + f64::from(body.h) * 0.5;
    let half = f64::from(body.h) * 0.5;
    let dev_top = f64::from(body.y) * scale;
    let dev_bot = f64::from(body.bottom()) * scale;
    // A one-device-pixel center line keeps silence and subpixel amplitudes continuous.
    canvas.fill_rect(
        Rect::new(
            first.x as f32,
            (mid - pixel * 0.5) as f32,
            (last.x - first.x) as f32,
            pixel as f32,
        ),
        colour.with_alpha((f32::from(colour.a) * 0.55) as u8),
    );
    // Analytic anti-aliased column rasterizer: reuses a thread-local scratch buffer (zero per-frame
    // allocations) and renders smooth FL-style envelope contours without tiny-skia path/mask cost.
    WAVE_COLS.with(|buf| {
        let mut cols = buf.borrow_mut();
        cols.clear();
        cols.reserve(peaks.len());
        for p in peaks {
            let k = gain(p.x) * half;
            if !k.is_finite() || !p.lo.is_finite() || !p.hi.is_finite() {
                continue;
            }
            let x = (p.x * scale).floor() as i32;
            let top =
                ((mid - f64::from(p.hi.max(0.0)) * k) * scale - 0.5).clamp(dev_top, dev_bot) as f32;
            let bot =
                ((mid - f64::from(p.lo.min(0.0)) * k) * scale + 0.5).clamp(dev_top, dev_bot) as f32;
            let c = match colours.as_deref_mut() {
                Some(f) => f(p.x),
                None => colour,
            };
            if let Some(prev) = cols.last_mut()
                && prev.x == x
            {
                prev.top = prev.top.min(top);
                prev.bot = prev.bot.max(bot);
            } else {
                cols.push(WaveColumn {
                    x,
                    top,
                    bot,
                    color: c,
                });
            }
        }
        canvas.fill_waveform_columns(&cols);
    });
    canvas.pop_clip();
}
