// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Logical geometry, DPI pixel snapping, pixel-shift helpers, and magnetic detent math.

/// Map a continuous pitch drag to cents with a detent at each semitone.
/// The inverse mapping at the press position keeps an existing pitch from jumping.
pub fn magnetic_pitch(start: f32, delta: f32, limit: f32) -> f32 {
    const HOLD: f32 = theme::design::InteractionMetrics::DEFAULT.magnetic_pitch_hold_cents;
    const EDGE: f32 = theme::design::InteractionMetrics::DEFAULT.magnetic_pitch_edge_cents;
    let nearest = |v: f32| (v / 100.0).round() * 100.0;
    let anchor = nearest(start);
    let offset = start - anchor;
    let raw = if offset.abs() > 0.0 && offset.abs() < EDGE {
        anchor + offset.signum() * (HOLD + offset.abs() * (EDGE - HOLD) / EDGE)
    } else {
        start
    };
    let raw = (raw + delta).clamp(-limit, limit);
    let anchor = nearest(raw);
    let offset = raw - anchor;
    let d = offset.abs();
    let value = if d <= HOLD {
        anchor
    } else if d < EDGE {
        anchor + offset.signum() * (d - HOLD) * EDGE / (EDGE - HOLD)
    } else {
        raw
    };
    value.clamp(-limit, limit)
}

/// Map a continuous normalized `0..=1` drag from `start` by `delta` with a magnetic detent at `anchor`.
///
/// Inside `hold` around `anchor`, the output stays locked at `anchor`; between `hold` and `edge`, it smoothly catches
/// up to the linear drag position without jumping. An inverse mapping on `start` ensures starting a drag near
/// `anchor` never causes a sudden jump.
pub fn magnetic_detent(start: f32, delta: f32, anchor: f32, hold: f32, edge: f32) -> f32 {
    let start = start.clamp(0.0, 1.0);
    let anchor = anchor.clamp(0.0, 1.0);
    if hold <= 0.0 || edge <= hold {
        return (start + delta).clamp(0.0, 1.0);
    }
    let offset = start - anchor;
    let raw_start = if offset.abs() > 0.0 && offset.abs() < edge {
        anchor + offset.signum() * (hold + offset.abs() * (edge - hold) / edge)
    } else {
        start
    };
    let raw = (raw_start + delta).clamp(0.0, 1.0);
    let offset = raw - anchor;
    let d = offset.abs();
    let value = if d <= hold {
        anchor
    } else if d < edge {
        anchor + offset.signum() * (d - hold) * edge / (edge - hold)
    } else {
        raw
    };
    value.clamp(0.0, 1.0)
}

/// An axis-aligned rectangle in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }
    /// From inclusive pixel ranges, as the spec tables give them (`x0–x1`, `y0–y1`).
    pub const fn span(x0: f32, x1: f32, y0: f32, y1: f32) -> Self {
        Rect {
            x: x0,
            y: y0,
            w: x1 - x0 + 1.0,
            h: y1 - y0 + 1.0,
        }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(
            self.x + d,
            self.y + d,
            (self.w - 2.0 * d).max(0.0),
            (self.h - 2.0 * d).max(0.0),
        )
    }
    pub fn intersect(&self, o: &Rect) -> Rect {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        Rect::new(
            x,
            y,
            (self.right().min(o.right()) - x).max(0.0),
            (self.bottom().min(o.bottom()) - y).max(0.0),
        )
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Rect::new(
            x,
            y,
            self.right().max(o.right()) - x,
            self.bottom().max(o.bottom()) - y,
        )
    }
    pub fn outset(&self, d: f32) -> Rect {
        Rect::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }
}

/// Device span `[p0, p1)` of the logical span `[a, a + len)` at `scale`: both edges rounded, except that at a
/// fractional scale a thin span (a line or border, up to 2 logical px) keeps one width wherever it sits. Rounding
/// both edges of a 1 px line at 150 % gives 1 or 2 px depending on its position, so a grid's lines would alternate
/// thin and thick; this gives 1 px everywhere (spec: ui/ui-scaling.md §4).
pub fn snap_span(a: f32, len: f32, scale: f32) -> (i32, i32) {
    let p0 = (a * scale).round() as i32;
    if len > 0.0 && len <= 2.0 && scale.fract() != 0.0 {
        return (p0, p0 + ((len * scale + 0.25).floor() as i32).max(1));
    }
    (p0, ((a + len) * scale).round() as i32)
}

/// The device pixels (x0, y0, x1, y1), end-exclusive, that [`Canvas::shift`] moves for `r` on a `size` canvas at
/// `scale`: the edges rounded as a clip to `r` rounds them, cut to the canvas.
pub fn shift_area(r: Rect, scale: f32, (w, h): (u32, u32)) -> (i32, i32, i32, i32) {
    let px = |v: f32, max: u32| ((v * scale).round() as i32).clamp(0, max as i32);
    (px(r.x, w), px(r.y, h), px(r.right(), w), px(r.bottom(), h))
}

/// The device pixels wholly inside `r` (x0, y0, x1, y1), cut to the canvas: what [`Canvas::shift`] keeps in place.
pub fn keep_area(r: Rect, scale: f32, (w, h): (u32, u32)) -> (i32, i32, i32, i32) {
    let lo = |v: f32, max: u32| ((v * scale).ceil() as i32).clamp(0, max as i32);
    let hi = |v: f32, max: u32| ((v * scale).floor() as i32).clamp(0, max as i32);
    (lo(r.x, w), lo(r.y, h), hi(r.right(), w), hi(r.bottom(), h))
}

/// The device pixels wholly inside `r`, as a logical rect (empty when there are none): what a kept `r` keeps. A
/// pixel `r` covers only in part is not kept (it blends with what is under `r`).
pub fn inner_rect(r: Rect, scale: f32) -> Rect {
    let (x0, y0) = ((r.x * scale).ceil(), (r.y * scale).ceil());
    let (x1, y1) = ((r.right() * scale).floor(), (r.bottom() * scale).floor());
    Rect::new(
        x0 / scale,
        y0 / scale,
        ((x1 - x0) / scale).max(0.0),
        ((y1 - y0) / scale).max(0.0),
    )
}

/// Move the pixels of the device area `(x0, y0, x1, y1)` of an image (`stride` pixels a row) by `dx`, `dy`, except
/// those in the `keep` areas, as [`Canvas::shift`] does; also for a window buffer holding the same picture, so it
/// can follow the canvas.
pub fn shift_pixels<T: Copy>(
    data: &mut [T],
    stride: usize,
    (x0, y0, x1, y1): (i32, i32, i32, i32),
    dx: i32,
    dy: i32,
    keep: &[(i32, i32, i32, i32)],
) {
    // The destination pixels that have a source inside the area.
    let (dx0, dx1) = (x0.max(x0 + dx), x1.min(x1 + dx));
    let (dy0, dy1) = (y0.max(y0 + dy), y1.min(y1 + dy));
    if dx0 >= dx1 || dy0 >= dy1 {
        return;
    }
    let kept: Vec<_> = keep
        .iter()
        .map(|k| (k.0.max(x0), k.1.max(y0), k.2.min(x1), k.3.min(y1)))
        .filter(|k| k.0 < k.2 && k.1 < k.3)
        .map(|k| {
            let rows = (k.1..k.3).flat_map(|y| {
                &data[y as usize * stride + k.0 as usize..y as usize * stride + k.2 as usize]
            });
            (k, rows.copied().collect::<Vec<T>>())
        })
        .collect();
    let n = (dx1 - dx0) as usize;
    let mut copy = |y: i32| {
        let src = (y - dy) as usize * stride + (dx0 - dx) as usize;
        data.copy_within(src..src + n, y as usize * stride + dx0 as usize);
    };
    // Moving down, copy the bottom rows first so no source row is overwritten before it is read.
    if dy > 0 {
        (dy0..dy1).rev().for_each(&mut copy);
    } else {
        (dy0..dy1).for_each(&mut copy);
    }
    for (k, px) in kept {
        let w = (k.2 - k.0) as usize;
        for (y, row) in (k.1..k.3).zip(px.chunks_exact(w)) {
            let at = y as usize * stride + k.0 as usize;
            data[at..at + w].copy_from_slice(row);
        }
    }
}
