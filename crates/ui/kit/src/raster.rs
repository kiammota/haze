// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! CPU software rasterization, anti-aliased path coverage caching, and SIMD pixel blending for [`Canvas`].
//!
//! Isolates software pixel fills and coverage blitting from `Canvas` frame/clip orchestration (`lib.rs`)
//! and GPU draw-list recording (`draw.rs`, `gpu/`).

use tiny_skia::{FillRule, Paint};

use super::*;

/// Coverage (0..=255) of a shape, `w` x `h` device pixels.
pub(super) struct Coverage {
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) a: Vec<u8>,
}

/// A shape's coverage placed with its top-left at device pixel (x0, y0).
pub(super) struct Placed {
    pub(super) x0: i32,
    pub(super) y0: i32,
    pub(super) cov: Rc<Coverage>,
}

/// Per-channel subpixel coverage of a glyph over the device rect at (x0, y0), `w` x `h`.
pub(super) struct GlyphCoverage {
    pub(super) x0: i32,
    pub(super) y0: i32,
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) cov: Vec<[u8; 3]>,
}

/// Shapes larger than this (device pixels) are rasterized for the visible part only and not cached.
const BIG_SHAPE: i64 = 1 << 20;

pub(super) fn hash_path(h: &mut Fx, p: &tiny_skia::Path) {
    h.write_usize(p.verbs().len());
    for v in p.verbs() {
        h.write_u8(*v as u8);
    }
    for pt in p.points() {
        h.f32(pt.x);
        h.f32(pt.y);
    }
}

pub(super) fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

impl Canvas {
    /// Anti-aliased coverage of `path` at the canvas scale, filled (`stroke` None) or stroked, rasterized by
    /// tiny-skia into a shape-sized buffer and cached by the path, so a repaint of the same shape only blends.
    pub(super) fn coverage(
        &mut self,
        path: &tiny_skia::Path,
        stroke: Option<&Stroke>,
    ) -> Option<Placed> {
        let k = self.scale;
        // Device bounds, padded for anti-aliasing and the stroke (miter joins reach `miter_limit` half-widths out).
        let b = path.bounds();
        let pad = stroke.map_or(0.0, |s| s.width / 2.0 * s.miter_limit.max(1.5));
        let x0 = ((b.left() - pad) * k).floor() as i32 - 1;
        let y0 = ((b.top() - pad) * k).floor() as i32 - 1;
        let x1 = ((b.right() + pad) * k).ceil() as i32 + 1;
        let y1 = ((b.bottom() + pad) * k).ceil() as i32 + 1;
        let big = i64::from(x1 - x0) * i64::from(y1 - y0) > BIG_SHAPE;
        let (x0, y0, x1, y1) = if big {
            let (cx0, cy0, cx1, cy1) = self.clip_bounds();
            (x0.max(cx0), y0.max(cy0), x1.min(cx1), y1.min(cy1))
        } else {
            (x0, y0, x1, y1)
        };
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let (w, h) = (x1 - x0, y1 - y0);
        // The shape is drawn from its points relative to its pixel origin, snapped to 1/64 px, and cached by those: the
        // same shape moved by whole pixels (a scrolled view) reuses its coverage, and the pixels depend only on the
        // key, so every repaint draws a shape the same way. Shapes too big to cache are drawn for the visible part.
        let q = |v: f32, o: i32| ((v * k - o as f32) * 64.0).round() as i32;
        let pts: Vec<(i32, i32)> = path
            .points()
            .iter()
            .map(|pt| (q(pt.x, x0), q(pt.y, y0)))
            .collect();
        let key = (!big).then(|| {
            let mut hs = Fx::default();
            hs.f32(k);
            match stroke {
                None => hs.write_u8(1),
                Some(s) => {
                    hs.write_u8(2);
                    hs.f32(s.width);
                    hs.f32(s.miter_limit);
                    hs.write_u8(s.line_cap as u8);
                    hs.write_u8(s.line_join as u8);
                }
            }
            hs.write_i32(w);
            hs.write_i32(h);
            hs.write_usize(path.verbs().len());
            for v in path.verbs() {
                hs.write_u8(*v as u8);
            }
            for &(x, y) in &pts {
                hs.write_i32(x);
                hs.write_i32(y);
            }
            hs.finish()
        });
        if let Some(c) = key.and_then(|key| self.shapes.get(key)) {
            return Some(Placed {
                x0,
                y0,
                cov: c.clone(),
            });
        }
        let snapped = rebuild_path(path, &pts)?;
        let mut pm = Pixmap::new(w as u32, h as u32)?;
        let p = paint(Color::rgb(0xffffff));
        match stroke {
            None => pm.fill_path(&snapped, &p, FillRule::Winding, Transform::identity(), None),
            Some(s) => {
                // In device pixels: the width scales with the canvas (hairlines below one device pixel as before).
                let s = Stroke {
                    width: s.width * k,
                    ..s.clone()
                };
                pm.stroke_path(&snapped, &p, &s, Transform::identity(), None)
            }
        }
        let a: Vec<u8> = pm.pixels().iter().map(|px| px.alpha()).collect();
        let c = Rc::new(Coverage { w, h, a });
        if let Some(key) = key {
            self.shapes.insert(key, c.clone(), c.a.len() + 64);
        }
        Some(Placed { x0, y0, cov: c })
    }

    /// Blend `top` through `cov` inside the clip; with `grad` = (bottom, y_top, y_bottom) in device pixels the
    /// colour runs from `top` to `bottom` down that span (a vertical linear gradient sampled at pixel centres).
    pub(super) fn blend(&mut self, cov: &Placed, top: Color, grad: Option<(Color, f32, f32)>) {
        for i in 0..self.clip_count() {
            let clip = self.clip_at(i);
            self.blend_in(clip, cov, top, grad);
        }
    }

    fn blend_in(
        &mut self,
        (cx0, cy0, cx1, cy1): (i32, i32, i32, i32),
        p: &Placed,
        top: Color,
        grad: Option<(Color, f32, f32)>,
    ) {
        let cov = &*p.cov;
        let (x0, x1) = (p.x0.max(cx0), (p.x0 + cov.w).min(cx1));
        let (y0, y1) = (p.y0.max(cy0), (p.y0 + cov.h).min(cy1));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        self.mark(x0, y0, x1, y1);
        let pw = self.pixmap.width() as usize;
        let n = (x1 - x0) as usize;
        let data = self.pixmap.data_mut();
        for y in y0..y1 {
            let c = match grad {
                Some((bottom, g0, g1)) => top.mix(
                    bottom,
                    ((y as f32 + 0.5 - g0) / (g1 - g0).max(1e-3)).clamp(0.0, 1.0),
                ),
                None => top,
            };
            if c.a == 0 {
                continue;
            }
            let src = &cov.a[((y - p.y0) * cov.w + (x0 - p.x0)) as usize..][..n];
            let dst = &mut data[(y as usize * pw + x0 as usize) * 4..][..n * 4];
            blend_cov_row(dst.as_chunks_mut::<4>().0, src, c);
        }
    }

    /// Blend through `cov` with a colour per device-pixel column: column `x` (device) takes `cols[x - cov.x0]`.
    fn blend_columns(&mut self, p: &Placed, cols: &[Color]) {
        for i in 0..self.clip_count() {
            let clip = self.clip_at(i);
            self.blend_columns_in(clip, p, cols);
        }
    }

    fn blend_columns_in(
        &mut self,
        (cx0, cy0, cx1, cy1): (i32, i32, i32, i32),
        p: &Placed,
        cols: &[Color],
    ) {
        let cov = &*p.cov;
        let (x0, x1) = (p.x0.max(cx0), (p.x0 + cov.w).min(cx1));
        let (y0, y1) = (p.y0.max(cy0), (p.y0 + cov.h).min(cy1));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        self.mark(x0, y0, x1, y1);
        let pw = self.pixmap.width() as usize;
        let n = (x1 - x0) as usize;
        let cols = &cols[(x0 - p.x0) as usize..][..n];
        let data = self.pixmap.data_mut();
        for y in y0..y1 {
            let src = &cov.a[((y - p.y0) * cov.w + (x0 - p.x0)) as usize..][..n];
            let dst = &mut data[(y as usize * pw + x0 as usize) * 4..][..n * 4];
            let dst = dst.as_chunks_mut::<4>().0;
            // Runs of one colour blend together.
            let mut i = 0;
            while i < n {
                let c = cols[i];
                let j = (i + 1..n).find(|&j| cols[j] != c).unwrap_or(n);
                if c.a != 0 {
                    blend_cov_row(&mut dst[i..j], &src[i..j], c);
                }
                i = j;
            }
        }
    }

    /// Fill (`stroke` None) or stroke `path` with a colour per device-pixel column, `color` called once per column
    /// with the logical x of its centre. The shape's pixels are the ones `fill` / `stroke` draw.
    pub(super) fn columns(
        &mut self,
        path: &tiny_skia::Path,
        stroke: Option<&Stroke>,
        color: &mut dyn FnMut(f32) -> Color,
    ) {
        let pad = stroke.map_or(1.0, |s| s.width + 1.0);
        if self.outside(path.bounds(), pad) {
            return;
        }
        if let Some(cov) = self.coverage(path, stroke) {
            let k = self.scale;
            let cols: Vec<Color> = (0..cov.cov.w)
                .map(|i| color((cov.x0 + i) as f32 / k + 0.5 / k))
                .collect();
            self.blend_columns(&cov, &cols);
        }
    }

    /// Direct analytic anti-aliased waveform envelope rasterizer (zero heap allocations, zero path/mask
    /// overhead). Each [`WaveColumn`] covers one device-pixel column `x` with sub-pixel device Y bounds
    /// `[top, bot]`; neighboring columns (`x - 1`, `x + 1`) form exact piecewise-linear top/bottom contours
    /// so slopes and transients render smooth like a filled polygon while interior pixels write solid.
    pub fn fill_waveform_columns(&mut self, cols: &[WaveColumn]) {
        if cols.is_empty() {
            return;
        }
        for i in 0..self.clip_count() {
            let clip = self.clip_at(i);
            self.fill_waveform_columns_in(clip, cols);
        }
    }

    fn fill_waveform_columns_in(
        &mut self,
        (cx0, cy0, cx1, cy1): (i32, i32, i32, i32),
        cols: &[WaveColumn],
    ) {
        if cx0 >= cx1 || cy0 >= cy1 {
            return;
        }
        let mut mx0 = cx1;
        let mut mx1 = cx0;
        let mut my0 = cy1;
        let mut my1 = cy0;
        for c in cols {
            if c.x < cx0 || c.x >= cx1 || c.color.a == 0 {
                continue;
            }
            let y0 = (c.top.floor() as i32 - 1).max(cy0);
            let y1 = (c.bot.ceil() as i32 + 1).min(cy1);
            if y0 < y1 {
                mx0 = mx0.min(c.x);
                mx1 = mx1.max(c.x + 1);
                my0 = my0.min(y0);
                my1 = my1.max(y1);
            }
        }
        if mx0 >= mx1 || my0 >= my1 {
            return;
        }
        self.mark(mx0, my0, mx1, my1);
        let pw = self.pixmap.width() as usize;
        let data = self.pixmap.data_mut();
        let div = |x: u32| (x * 0x8081) >> 23;
        let blend_px = |data: &mut [u8], x: usize, y: usize, c: Color, cov: u8| {
            if cov == 0 {
                return;
            }
            let off = (y * pw + x) * 4;
            let al = div(u32::from(cov) * u32::from(c.a) + 127);
            if al == 0 {
                return;
            }
            if al == 255 {
                data[off] = c.r;
                data[off + 1] = c.g;
                data[off + 2] = c.b;
                data[off + 3] = 255;
            } else {
                let inv = 255 - al;
                data[off] = div(u32::from(c.r) * al + u32::from(data[off]) * inv + 127) as u8;
                data[off + 1] =
                    div(u32::from(c.g) * al + u32::from(data[off + 1]) * inv + 127) as u8;
                data[off + 2] =
                    div(u32::from(c.b) * al + u32::from(data[off + 2]) * inv + 127) as u8;
                data[off + 3] = div(255 * al + u32::from(data[off + 3]) * inv + 127) as u8;
            }
        };
        for idx in 0..cols.len() {
            let col = cols[idx];
            if col.x < cx0 || col.x >= cx1 || col.color.a == 0 {
                continue;
            }
            let prev = idx
                .checked_sub(1)
                .map(|j| cols[j])
                .filter(|p| p.x == col.x - 1)
                .unwrap_or(col);
            let next = cols
                .get(idx + 1)
                .copied()
                .filter(|n| n.x == col.x + 1)
                .unwrap_or(col);
            let t_l = 0.5 * (prev.top + col.top);
            let t_r = 0.5 * (col.top + next.top);
            let b_l = 0.5 * (prev.bot + col.bot);
            let b_r = 0.5 * (col.bot + next.bot);
            let top_min = t_l.min(col.top).min(t_r);
            let top_max = t_l.max(col.top).max(t_r);
            let bot_min = b_l.min(col.bot).min(b_r);
            let bot_max = b_l.max(col.bot).max(b_r);
            let y0 = (top_min.floor() as i32).max(cy0);
            let y1 = (bot_max.ceil() as i32).min(cy1);
            if y0 >= y1 {
                continue;
            }
            let solid_y0 = (top_max.ceil() as i32).clamp(y0, y1);
            let solid_y1 = (bot_min.floor() as i32).clamp(solid_y0, y1);
            let x = col.x as usize;
            let c = col.color;
            // Top anti-aliased edge fringe.
            for y in y0..solid_y0 {
                let yf = y as f32;
                let cov_top =
                    0.5 * (edge_cov_below(yf, t_l, col.top) + edge_cov_below(yf, col.top, t_r));
                let cov_bot =
                    0.5 * (edge_cov_below(yf, b_l, col.bot) + edge_cov_below(yf, col.bot, b_r));
                let cov = ((cov_top - cov_bot).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                blend_px(data, x, y as usize, c, cov);
            }
            // Fully covered vertical interior: zero edge math.
            if c.a == 255 {
                for y in solid_y0..solid_y1 {
                    let off = (y as usize * pw + x) * 4;
                    data[off] = c.r;
                    data[off + 1] = c.g;
                    data[off + 2] = c.b;
                    data[off + 3] = 255;
                }
            } else {
                for y in solid_y0..solid_y1 {
                    blend_px(data, x, y as usize, c, 255);
                }
            }
            // Bottom anti-aliased edge fringe.
            for y in solid_y1..y1 {
                let yf = y as f32;
                let cov_top =
                    0.5 * (edge_cov_below(yf, t_l, col.top) + edge_cov_below(yf, col.top, t_r));
                let cov_bot =
                    0.5 * (edge_cov_below(yf, b_l, col.bot) + edge_cov_below(yf, col.bot, b_r));
                let cov = ((cov_top - cov_bot).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                blend_px(data, x, y as usize, c, cov);
            }
        }
    }

    /// One cell of a picture made of adjacent cells (meter and analyzer columns, waveform columns, heatmap cells):
    /// both edges rounded, so neighbours tile without gaps or overlaps at any scale. `fill_rect` keeps a thin
    /// rect's width instead, right for a lone line but at 150 % it leaves a gap after every other 1 px column
    /// (spec: ui/ui-scaling.md §4).
    pub fn fill_cell(&mut self, r: Rect, c: Color) {
        let k = self.scale;
        let span = |a: f32, len: f32| ((a * k).round() as i32, ((a + len) * k).round() as i32);
        self.fill_px(span(r.x, r.w), span(r.y, r.h), c, c);
    }

    pub(super) fn fill_rect_vgrad(&mut self, r: Rect, top: Color, bottom: Color) {
        let sc = self.scale;
        self.fill_px(
            snap_span(r.x, r.w, sc),
            snap_span(r.y, r.h, sc),
            top,
            bottom,
        );
    }

    /// Fill the device-pixel span `[rx0, rx1) x [ry0, ry1)` inside the clip, `top` to `bottom` down the span.
    fn fill_px(&mut self, rx: (i32, i32), ry: (i32, i32), top: Color, bottom: Color) {
        for i in 0..self.clip_count() {
            let clip = self.clip_at(i);
            self.fill_px_in(clip, rx, ry, top, bottom);
        }
    }

    fn fill_px_in(
        &mut self,
        (cx0, cy0, cx1, cy1): (i32, i32, i32, i32),
        (rx0, rx1): (i32, i32),
        (ry0, ry1): (i32, i32),
        top: Color,
        bottom: Color,
    ) {
        let (x0, x1) = (rx0.max(cx0), rx1.min(cx1));
        let (y0, y1) = (ry0.max(cy0), ry1.min(cy1));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        if let Some((vx0, vy0, vx1, vy1)) = self.cover
            && vx0 < x1
            && vx1 > x0
            && vy0 < y1
            && vy1 > y0
        {
            // Fill only around the covered rect: the bands above and below, then left and right of it.
            let cover = self.cover.take();
            let (mx0, mx1) = (vx0.max(x0), vx1.min(x1));
            let (my0, my1) = (vy0.max(y0), vy1.min(y1));
            for (bx0, by0, bx1, by1) in [
                (x0, y0, x1, my0),
                (x0, my1, x1, y1),
                (x0, my0, mx0, my1),
                (mx1, my0, x1, my1),
            ] {
                if bx0 < bx1 && by0 < by1 {
                    self.fill_px_in((bx0, by0, bx1, by1), (rx0, rx1), (ry0, ry1), top, bottom);
                }
            }
            self.cover = cover;
            return;
        }
        self.mark(x0, y0, x1, y1);
        let pw = self.pixmap.width() as usize;
        let span = (ry1 - ry0).max(1) as f32;
        let flat = top == bottom;
        let (x0, x1) = (x0 as usize, x1 as usize);
        let data = self.pixmap.data_mut();
        // SAFETY: a u32 view of whole RGBA pixels; `align_to_mut` hands back any unaligned head, and the pixmap's
        // allocation is aligned in practice (the byte path below covers it otherwise).
        let (head, px, _) = unsafe { data.align_to_mut::<u32>() };
        if !head.is_empty() {
            return Self::fill_bytes(data, pw, (x0, x1), (y0, y1), ry0, span, top, bottom);
        }
        for y in y0..y1 {
            let c = if flat {
                top
            } else {
                top.mix(bottom, (y - ry0) as f32 / span)
            };
            let row = &mut px[y as usize * pw + x0..y as usize * pw + x1];
            if c.a == 255 {
                let v = u32::from_ne_bytes([c.r, c.g, c.b, 255]);
                if row.len() <= 4 {
                    // Thin vertical lines (grid lines): one or two pixels a row, so no per-row fill call.
                    for p in row {
                        *p = v;
                    }
                } else {
                    row.fill(v);
                }
            } else if c.a > 0 {
                blend_row(row, c);
            }
        }
    }

    /// `fill_px_in` on bytes (an unaligned pixmap, not expected in practice).
    #[allow(clippy::too_many_arguments)]
    fn fill_bytes(
        data: &mut [u8],
        pw: usize,
        (x0, x1): (usize, usize),
        (y0, y1): (i32, i32),
        ry0: i32,
        span: f32,
        top: Color,
        bottom: Color,
    ) {
        for y in y0..y1 {
            let c = if top == bottom {
                top
            } else {
                top.mix(bottom, (y - ry0) as f32 / span)
            };
            let (sa, inv) = (u32::from(c.a), 255 - u32::from(c.a));
            for d in data[(y as usize * pw + x0) * 4..(y as usize * pw + x1) * 4]
                .as_chunks_mut::<4>()
                .0
            {
                for (k, s) in [c.r, c.g, c.b].into_iter().enumerate() {
                    d[k] = ((u32::from(s) * sa + u32::from(d[k]) * inv) / 255) as u8;
                }
            }
        }
    }

    /// Elliptical radial gradient over `r`: `center` at the middle, `edge` where the normalized
    /// distance reaches 1 (the half-width / half-height), falling off with the square of the distance.
    pub fn fill_radial(&mut self, r: Rect, center: Color, edge: Color) {
        for i in 0..self.clip_count() {
            let clip = self.clip_at(i);
            self.fill_radial_in(clip, r, center, edge);
        }
    }

    fn fill_radial_in(
        &mut self,
        (cx0, cy0, cx1, cy1): (i32, i32, i32, i32),
        r: Rect,
        center: Color,
        edge: Color,
    ) {
        let k = self.scale;
        let x0 = ((r.x * k).round() as i32).max(cx0);
        let x1 = ((r.right() * k).round() as i32).min(cx1);
        let y0 = ((r.y * k).round() as i32).max(cy0);
        let y1 = ((r.bottom() * k).round() as i32).min(cy1);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        self.mark(x0, y0, x1, y1);
        let (mx, my) = (r.cx() * k, r.cy() * k);
        let (hw, hh) = ((r.w * k / 2.0).max(0.5), (r.h * k / 2.0).max(0.5));
        let pw = self.pixmap.width() as usize;
        let data = self.pixmap.data_mut();
        for y in y0..y1 {
            let ny = (y as f32 + 0.5 - my) / hh;
            for x in x0..x1 {
                let nx = (x as f32 + 0.5 - mx) / hw;
                let t = nx * nx + ny * ny;
                let i = (y as usize * pw + x as usize) * 4;
                let l = |a: u8, b: u8| {
                    (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                data[i] = l(center.r, edge.r);
                data[i + 1] = l(center.g, edge.g);
                data[i + 2] = l(center.b, edge.b);
                data[i + 3] = 255;
            }
        }
    }

    /// Set single device pixels (corner details); `a` = 255 replaces, less blends.
    pub fn pixel(&mut self, x: f32, y: f32, c: Color) {
        self.fill_rect(Rect::new(x, y, 1.0, 1.0), c);
    }
}

/// Blend `c` (straight alpha) over a row of pixels: `(c * a + d * (255 - a)) / 255` per channel, truncated, alpha
/// included (a cleared layer isn't opaque).
/// `x / 255 == (x * 0x8081) >> 23` for every x up to 255 * 255; four pixels at a time with SSE2 (x86-64 baseline).
pub(super) fn blend_row(row: &mut [u32], c: Color) {
    let sa = u32::from(c.a);
    let inv = 255 - sa;
    let (pr, pg, pb) = (
        u32::from(c.r) * sa,
        u32::from(c.g) * sa,
        u32::from(c.b) * sa,
    );
    #[cfg(target_arch = "x86_64")]
    let row = {
        use std::arch::x86_64::*;
        let (chunks, rest) = row.as_chunks_mut::<4>();
        // SAFETY: SSE2 is always available on x86-64; the loads and stores are unaligned and stay inside the chunk.
        unsafe {
            let (r, g, b, a) = (pr as i16, pg as i16, pb as i16, (255 * sa) as u16 as i16);
            let src = _mm_setr_epi16(r, g, b, a, r, g, b, a);
            let invv = _mm_set1_epi16(inv as i16);
            let magic = _mm_set1_epi16(0x8081u16 as i16);
            let zero = _mm_setzero_si128();
            for ch in chunks {
                let p = ch.as_mut_ptr().cast::<__m128i>();
                let d = _mm_loadu_si128(p);
                // Bytes to 16-bit lanes (two pixels per register); d * inv + src stays within 255 * 255.
                let lo = _mm_add_epi16(_mm_mullo_epi16(_mm_unpacklo_epi8(d, zero), invv), src);
                let hi = _mm_add_epi16(_mm_mullo_epi16(_mm_unpackhi_epi8(d, zero), invv), src);
                let lo = _mm_srli_epi16(_mm_mulhi_epu16(lo, magic), 7);
                let hi = _mm_srli_epi16(_mm_mulhi_epu16(hi, magic), 7);
                _mm_storeu_si128(p, _mm_packus_epi16(lo, hi));
            }
        }
        rest
    };
    let div = |x: u32| (x * 0x8081) >> 23;
    for p in row {
        let [r, g, b, a] = p.to_ne_bytes();
        *p = u32::from_ne_bytes([
            div(pr + u32::from(r) * inv) as u8,
            div(pg + u32::from(g) * inv) as u8,
            div(pb + u32::from(b) * inv) as u8,
            div(255 * sa + u32::from(a) * inv) as u8,
        ]);
    }
}

/// `path`'s verbs with new points given in 1/64 device pixels.
fn rebuild_path(path: &tiny_skia::Path, pts: &[(i32, i32)]) -> Option<tiny_skia::Path> {
    use tiny_skia::PathSegment;
    let mut it = pts.iter().map(|&(x, y)| (x as f32 / 64.0, y as f32 / 64.0));
    let mut pb = PathBuilder::new();
    // Segments come in point order: one point per move / line, two per quad, three per cubic.
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(_) => {
                let (x, y) = it.next()?;
                pb.move_to(x, y);
            }
            PathSegment::LineTo(_) => {
                let (x, y) = it.next()?;
                pb.line_to(x, y);
            }
            PathSegment::QuadTo(..) => {
                let ((x1, y1), (x, y)) = (it.next()?, it.next()?);
                pb.quad_to(x1, y1, x, y);
            }
            PathSegment::CubicTo(..) => {
                let ((x1, y1), (x2, y2), (x, y)) = (it.next()?, it.next()?, it.next()?);
                pb.cubic_to(x1, y1, x2, y2, x, y);
            }
            PathSegment::Close => pb.close(),
        }
    }
    pb.finish()
}

/// Blend `c` over a row of pixels through per-pixel coverage `cov`: with `al = (cov * a + 127) / 255`, each channel
/// becomes `(c * al + d * (255 - al) + 127) / 255`, and alpha as if `c` were 255 (a cleared layer isn't opaque). Four
/// pixels at a time with SSE2 (x86-64 baseline); the
/// division is `(x * 0x8081) >> 23`, exact for every 16-bit x.
pub(super) fn blend_cov_row(row: &mut [[u8; 4]], cov: &[u8], c: Color) {
    let ca = u32::from(c.a);
    let div = |x: u32| (x * 0x8081) >> 23;
    #[cfg(target_arch = "x86_64")]
    let (row, cov) = {
        use std::arch::x86_64::*;
        let (chunks, rest) = row.as_chunks_mut::<4>();
        let n = chunks.len() * 4;
        // SAFETY: SSE2 is always available on x86-64; loads and stores are unaligned and stay inside each chunk.
        unsafe {
            let (r, g, b) = (i16::from(c.r), i16::from(c.g), i16::from(c.b));
            let src = _mm_setr_epi16(r, g, b, 255, r, g, b, 255);
            let ca_v = _mm_set1_epi16(c.a.into());
            let full = _mm_set1_epi16(255);
            let half = _mm_set1_epi16(127);
            let magic = _mm_set1_epi16(0x8081u16 as i16);
            let zero = _mm_setzero_si128();
            for (ch, cv) in chunks.iter_mut().zip(cov.as_chunks::<4>().0) {
                let cw = u32::from_le_bytes(*cv);
                if cw == 0 {
                    continue;
                }
                // Coverage to alpha (16-bit lanes), then each pixel's alpha spread over its four channels.
                let cv16 = _mm_unpacklo_epi8(_mm_cvtsi32_si128(cw as i32), zero);
                let al = _mm_srli_epi16(
                    _mm_mulhi_epu16(_mm_add_epi16(_mm_mullo_epi16(cv16, ca_v), half), magic),
                    7,
                );
                let al2 = _mm_unpacklo_epi16(al, al);
                let (alo, ahi) = (_mm_unpacklo_epi32(al2, al2), _mm_unpackhi_epi32(al2, al2));
                let p = ch.as_mut_ptr().cast::<__m128i>();
                let d = _mm_loadu_si128(p);
                let mix = |d16: __m128i, a: __m128i| {
                    let x = _mm_add_epi16(
                        _mm_add_epi16(
                            _mm_mullo_epi16(src, a),
                            _mm_mullo_epi16(d16, _mm_sub_epi16(full, a)),
                        ),
                        half,
                    );
                    _mm_srli_epi16(_mm_mulhi_epu16(x, magic), 7)
                };
                let lo = mix(_mm_unpacklo_epi8(d, zero), alo);
                let hi = mix(_mm_unpackhi_epi8(d, zero), ahi);
                _mm_storeu_si128(p, _mm_packus_epi16(lo, hi));
            }
        }
        (rest, &cov[n..])
    };
    for (d, &a) in row.iter_mut().zip(cov) {
        if a == 0 {
            continue;
        }
        let al = div(u32::from(a) * ca + 127);
        let inv = 255 - al;
        for (k, s) in [c.r, c.g, c.b, 255].into_iter().enumerate() {
            d[k] = div(u32::from(s) * al + u32::from(d[k]) * inv + 127) as u8;
        }
    }
}

/// One device-pixel column of an anti-aliased waveform envelope, in device-pixel Y coordinates.
#[derive(Clone, Copy)]
pub struct WaveColumn {
    /// Device-pixel X coordinate of this column.
    pub x: i32,
    /// Sub-pixel device Y of the upper envelope (smaller Y = higher on screen).
    pub top: f32,
    /// Sub-pixel device Y of the lower envelope (`bot >= top`).
    pub bot: f32,
    /// Column color.
    pub color: Color,
}

/// Exact area fraction of pixel row `[y, y + 1]` that lies below the linear segment `(0, a) -> (1, b)`.
#[inline]
fn edge_cov_below(y: f32, a: f32, b: f32) -> f32 {
    let lo = a.min(b);
    let hi = a.max(b);
    let y_next = y + 1.0;
    if y_next <= lo {
        return 0.0;
    }
    if y >= hi {
        return 1.0;
    }
    let d = hi - lo;
    if d < 1e-4 {
        return (y_next - lo).clamp(0.0, 1.0);
    }
    let y0 = y.max(lo);
    let y1 = y_next.min(hi);
    let slope_area = (y1 - y0) * 0.5 * ((y0 - lo) + (y1 - lo)) / d;
    let solid_area = (y_next - hi).max(0.0);
    (slope_area + solid_area).clamp(0.0, 1.0)
}
