// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Vector shapes, rounded rectangles, arcs, polylines, and gradient fills on [`Canvas`].

use super::*;

impl Canvas {
    /// Vertical gradient fill (rounded when `radius > 0`).
    pub fn fill_rect_gradient(&mut self, r: Rect, top: Color, bottom: Color, radius: f32) {
        if self.gpu_draws.is_some() {
            let k = self.scale;
            let bounds = Rect::new(
                0.0,
                0.0,
                self.pixmap.width() as f32 / k,
                self.pixmap.height() as f32 / k,
            );
            for i in 0..self.clip_count() {
                let (x0, y0, x1, y1) = self.clip_at(i);
                let clip = Rect::new(
                    x0 as f32 / k,
                    y0 as f32 / k,
                    (x1 - x0) as f32 / k,
                    (y1 - y0) as f32 / k,
                )
                .intersect(&bounds);
                if let Some(draws) = &mut self.gpu_draws {
                    let _ = draws.push_gradient_rounded_rect(r, radius, top, bottom, 1.0, clip);
                }
            }
        }
        if radius <= 0.0 {
            self.fill_rect_vgrad(r, top, bottom);
            return;
        }
        let Some(path) = rrect_path(r, radius) else {
            return;
        };
        if self.outside(path.bounds(), 1.0) {
            return;
        }
        if let Some(cov) = self.coverage(&path, None) {
            let k = self.scale;
            self.blend(&cov, top, Some((bottom, r.y * k, r.bottom() * k)));
        }
    }

    pub fn fill_rrect(&mut self, r: Rect, radius: f32, c: Color) {
        self.record_rect(r, radius, c, None);
        // Large opaque shapes: a native middle plus two small corner caps (anti-aliased paths are
        // proportional to area, which makes tall strips expensive).
        let rad = radius.min(r.w / 2.0).min(r.h / 2.0);
        if c.a == 255 && rad > 0.0 && r.w * r.h > 1500.0 && r.h > 4.0 * rad + 2.0 {
            self.fill_rect(Rect::new(r.x, r.y + rad, r.w, r.h - 2.0 * rad), c);
            for cap in [
                Rect::new(r.x, r.y, r.w, 2.0 * rad),
                Rect::new(r.x, r.bottom() - 2.0 * rad, r.w, 2.0 * rad),
            ] {
                if let Some(path) = rrect_path(cap, rad) {
                    self.fill(&path, c);
                }
            }
            return;
        }
        if let Some(path) = rrect_path(r, radius) {
            self.fill(&path, c);
        }
    }

    pub fn stroke_rrect(&mut self, r: Rect, radius: f32, width: f32, c: Color) {
        if radius <= 2.5 && c.a == 255 && (r.w > 40.0 || r.h > 40.0) {
            // Square-cornered outline from four native rects.
            self.fill_rect(Rect::new(r.x, r.y, r.w, width), c);
            self.fill_rect(Rect::new(r.x, r.bottom() - width, r.w, width), c);
            self.fill_rect(Rect::new(r.x, r.y + width, width, r.h - 2.0 * width), c);
            self.fill_rect(
                Rect::new(r.right() - width, r.y + width, width, r.h - 2.0 * width),
                c,
            );
            return;
        }
        let r = r.inset(width / 2.0);
        if let Some(path) = rrect_path(r, radius) {
            self.stroke(&path, width, c);
        }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Color) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(path) = pb.finish() {
            self.stroke(&path, width, c);
        }
    }

    /// Polyline (open) or polygon outline.
    pub fn polyline(&mut self, pts: &[(f32, f32)], width: f32, c: Color) {
        if let Some(path) = poly_path(pts, false) {
            self.stroke(&path, width, c);
        }
    }

    /// Anti-aliased polyline with round caps and joins (no sharp miter spikes).
    pub fn polyline_smooth(&mut self, pts: &[(f32, f32)], width: f32, c: Color) {
        if let Some(path) = poly_path(pts, false) {
            self.stroke_smooth(&path, width, c);
        }
    }

    pub fn fill_polygon(&mut self, pts: &[(f32, f32)], c: Color) {
        if let Some(path) = poly_path(pts, true) {
            self.fill(&path, c);
        }
    }

    /// `fill_polygon` coloured column by column (colourful waveforms): each device-pixel column takes `color(x)`, `x`
    /// the logical x of the column's centre.
    pub fn fill_polygon_columns(
        &mut self,
        pts: &[(f32, f32)],
        color: &mut dyn FnMut(f32) -> Color,
    ) {
        if let Some(path) = poly_path(pts, true) {
            self.columns(&path, None, color);
        }
    }

    /// `polyline` coloured column by column, as `fill_polygon_columns`.
    pub fn polyline_columns(
        &mut self,
        pts: &[(f32, f32)],
        width: f32,
        color: &mut dyn FnMut(f32) -> Color,
    ) {
        if let Some(path) = poly_path(pts, false) {
            let s = Stroke {
                width,
                ..Stroke::default()
            };
            self.columns(&path, Some(&s), color);
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        self.record_rect(Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r), r, c, None);
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            self.fill(&path, c);
        }
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Color) {
        self.record_rect(
            Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r),
            r,
            Color::rgb(0).with_alpha(0),
            Some(DrawBorder { color: c, width }),
        );
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            self.stroke(&path, width, c);
        }
    }

    /// Arc from `start` sweeping `sweep` radians (0 = 3 o'clock, positive = clockwise on screen).
    #[expect(
        clippy::too_many_arguments,
        reason = "An arc is specified by its center, radius, angles, width and color."
    )]
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, start: f32, sweep: f32, width: f32, c: Color) {
        let steps = ((sweep.abs() * r / 2.0).ceil() as usize).clamp(4, 128);
        let pts: Vec<(f32, f32)> = (0..=steps)
            .map(|i| {
                let a = start + sweep * i as f32 / steps as f32;
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        if let Some(path) = poly_path(&pts, false) {
            if self.outside(path.bounds(), width + 1.0) {
                return;
            }
            let s = Stroke {
                width,
                line_cap: LineCap::Round,
                ..Stroke::default()
            };
            if let Some(cov) = self.coverage(&path, Some(&s)) {
                self.blend(&cov, c, None);
            }
        }
    }

    pub fn fill(&mut self, path: &tiny_skia::Path, c: Color) {
        if self.outside(path.bounds(), 1.0) {
            return;
        }
        if let Some(cov) = self.coverage(path, None) {
            self.blend(&cov, c, None);
        }
    }

    pub fn stroke(&mut self, path: &tiny_skia::Path, width: f32, c: Color) {
        if self.outside(path.bounds(), width + 1.0) {
            return;
        }
        let s = Stroke {
            width,
            ..Stroke::default()
        };
        if let Some(cov) = self.coverage(path, Some(&s)) {
            self.blend(&cov, c, None);
        }
    }

    /// Anti-aliased stroke with round caps and joins (ideal for waveforms and scopes).
    pub fn stroke_smooth(&mut self, path: &tiny_skia::Path, width: f32, c: Color) {
        if self.outside(path.bounds(), width + 1.0) {
            return;
        }
        let s = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        if let Some(cov) = self.coverage(path, Some(&s)) {
            self.blend(&cov, c, None);
        }
    }
}

pub(crate) fn rrect_path(r: Rect, radius: f32) -> Option<tiny_skia::Path> {
    if r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    let rad = radius.min(r.w / 2.0).min(r.h / 2.0);
    if rad <= 0.0 {
        return Some(PathBuilder::from_rect(tiny_skia::Rect::from_xywh(
            r.x, r.y, r.w, r.h,
        )?));
    }
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    let k = rad * 0.4477; // cubic approximation of a quarter circle
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + rad, y0);
    pb.line_to(x1 - rad, y0);
    pb.cubic_to(x1 - k, y0, x1, y0 + k, x1, y0 + rad);
    pb.line_to(x1, y1 - rad);
    pb.cubic_to(x1, y1 - k, x1 - k, y1, x1 - rad, y1);
    pb.line_to(x0 + rad, y1);
    pb.cubic_to(x0 + k, y1, x0, y1 - k, x0, y1 - rad);
    pb.line_to(x0, y0 + rad);
    pb.cubic_to(x0, y0 + k, x0 + k, y0, x0 + rad, y0);
    pb.close();
    pb.finish()
}

pub(crate) fn poly_path(pts: &[(f32, f32)], close: bool) -> Option<tiny_skia::Path> {
    let (first, rest) = pts.split_first()?;
    let mut pb = PathBuilder::new();
    pb.move_to(first.0, first.1);
    for p in rest {
        pb.line_to(p.0, p.1);
    }
    if close {
        pb.close();
    }
    pb.finish()
}
