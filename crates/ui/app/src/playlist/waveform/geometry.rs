// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::cell::RefCell;

use ui::Rect;

use super::peaks::Peak;

#[derive(Default)]
struct Contours {
    upper: Vec<(f32, f32)>,
    lower: Vec<(f32, f32)>,
    polygon: Vec<(f32, f32)>,
}

thread_local! {
    static CONTOURS: RefCell<Contours> = RefCell::new(Contours::default());
}

// Insert the crossing itself so a clipped segment follows the edge of the clip from that point on.
fn append(points: &mut Vec<(f32, f32)>, previous: Option<(f64, f64)>, x: f64, y: f64, body: Rect) {
    let top = f64::from(body.y);
    let bottom = f64::from(body.bottom());
    if let Some((px, py)) = previous
        && py != y
    {
        let edges = if y > py { [top, bottom] } else { [bottom, top] };
        for edge in edges {
            let t = (edge - py) / (y - py);
            if t > 0.0 && t < 1.0 {
                points.push(((px + (x - px) * t) as f32, edge as f32));
            }
        }
    }
    points.push((x as f32, y.clamp(top, bottom) as f32));
}

/// Build a filled envelope with independent, clipped upper and lower contours.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn with_polygon(
    peaks: &[Peak],
    body: Rect,
    gain: impl Fn(f64) -> f64,
    draw: impl FnOnce(&[(f32, f32)]),
) {
    CONTOURS.with(|cell| {
        let mut contours = cell.borrow_mut();
        let Contours {
            upper,
            lower,
            polygon,
        } = &mut *contours;
        upper.clear();
        lower.clear();
        polygon.clear();
        let mid = f64::from(body.y) + f64::from(body.h) * 0.5;
        let half = f64::from(body.h) * 0.5;
        let (mut prev_top, mut prev_bottom) = (None, None);
        for p in peaks {
            let k = gain(p.x) * half;
            if !k.is_finite() || !p.lo.is_finite() || !p.hi.is_finite() {
                continue;
            }
            // Draw each column from the zero line to its extrema, including one-sided signals.
            let top = mid - f64::from(p.hi.max(0.0)) * k;
            let bottom = mid - f64::from(p.lo.min(0.0)) * k;
            append(upper, prev_top, p.x, top, body);
            append(lower, prev_bottom, p.x, bottom, body);
            prev_top = Some((p.x, top));
            prev_bottom = Some((p.x, bottom));
        }
        polygon.extend_from_slice(upper);
        polygon.extend(lower.iter().rev().copied());
        draw(polygon);
        // An unusually large canvas should not retain its allocation indefinitely.
        for buffer in [upper, lower, polygon] {
            if buffer.capacity() > 65_536 {
                *buffer = Vec::new();
            }
        }
    });
}
