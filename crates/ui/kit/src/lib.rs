// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Haze painting: a CPU canvas with shapes (tiny-skia) and text (GDI ClearType on Windows).
//!
//! All coordinates are logical pixels; the canvas multiplies by `scale` (the window's DPI factor).
//! Text uses the bundled Cuprum face (see `text`).
// spec: ui/main-window.md §10 (typography)

mod cache;
mod canvas_text;
pub mod damage;
mod draw;
mod geom;
mod glyph;
mod image;
pub mod kit;
pub mod gpu;
mod layer;
pub mod piano_keys;
mod raster;
pub use raster::WaveColumn;
mod shapes;
pub mod tabler;
pub mod typography;
pub mod visualization;
mod text;

use std::hash::Hasher;
use std::rc::Rc;

use cache::{Fx, Lru};
pub use theme::Color;
pub use draw::{
    DrawBorder, DrawCommand, DrawList, FrameInfo, FrameInfoError, RasterCommand, RasterImage,
    RoundedRectCommand, TextRunCommand, TextureId, TextureQuadCommand,
};
pub use glyph::{path_data, Glyph};
pub use text::{font_count, Face, Font, GpuGlyph, GpuGlyphRun};
use tiny_skia::{LineCap, LineJoin, PathBuilder, Pixmap, PremultipliedColorU8, Stroke, Transform};

pub use canvas_text::TextAlign;
pub use geom::{
    inner_rect, keep_area, magnetic_detent, magnetic_pitch, shift_area, shift_pixels, snap_span,
    Rect,
};
pub use image::resample;
pub use layer::{Layer, Sprite};
#[cfg(test)]
use raster::{blend_cov_row, blend_row};
use raster::{hash_path, Coverage, GlyphCoverage};
use shapes::{poly_path, rrect_path};
/// The frame being painted.
pub struct Canvas {
    pub pixmap: Pixmap,
    pub scale: f32,
    gpu_draws: Option<DrawList>,
    text: text::TextEngine,
    /// Optional top-left device-pixel viewport for a scoped editor render.
    viewport: Option<(u32, u32)>,
    clips: Vec<Rect>,
    /// The frame's damage region as disjoint device rects (x0, y0, x1, y1); empty = the whole canvas.
    region: Vec<(i32, i32, i32, i32)>,
    /// Device rect that will be painted over opaquely later: rect fills skip it (see `set_cover`).
    cover: Option<(i32, i32, i32, i32)>,
    /// Anti-aliased coverage of filled / stroked paths, by path (relative to its pixel origin) and scale: most frames
    /// repaint the same shapes, and a scrolled view the same shapes moved by whole pixels.
    shapes: Lru<Rc<Coverage>>,
    /// Subpixel coverage of icon glyphs, by glyph (or icon and box) and scale.
    glyphs: Lru<Rc<GlyphCoverage>>,
    /// Device bounds of everything drawn since the last `take_drawn` (x0, y0, x1, y1).
    drawn: Option<(i32, i32, i32, i32)>,
}

/// The scale and clips `Canvas::rescale` replaced, for `Canvas::unscale`.
pub struct Rescaled {
    scale: f32,
    clips: Vec<Rect>,
}

impl Canvas {
    pub fn new(width: u32, height: u32, scale: f32) -> Result<Canvas, String> {
        FrameInfo::new(width, height, scale).map_err(|e| e.to_string())?;
        Ok(Canvas {
            pixmap: Pixmap::new(width.max(1), height.max(1)).ok_or("bad canvas size")?,
            scale,
            gpu_draws: None,
            text: text::TextEngine::new()?,
            viewport: None,
            clips: Vec::new(),
            region: Vec::new(),
            cover: None,
            shapes: Lru::new(32 << 20),
            glyphs: Lru::new(16 << 20),
            drawn: None,
        })
    }

    /// Resize (contents are cleared).
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        if let Some(p) = Pixmap::new(width.max(1), height.max(1)) {
            self.pixmap = p;
        }
        if scale != self.scale {
            // Cached coverage is per scale: entries for the old one would only wait to be evicted.
            self.shapes.clear();
            self.glyphs.clear();
        }
        self.scale = scale;
        self.clips.clear();
        self.region.clear();
        if self.gpu_draws.is_some()
            && let Ok(frame) = FrameInfo::new(width, height, scale)
        {
            self.gpu_draws = Some(DrawList::new(frame));
        }
    }

    pub fn needs_idle_trim(&self) -> bool {
        self.shapes.needs_idle_trim()
            || self.glyphs.needs_idle_trim()
            || self.text.needs_idle_trim()
    }

    pub fn trim_idle_caches(&mut self) {
        self.shapes.trim_idle();
        self.glyphs.trim_idle();
        self.text.trim_idle_caches();
        self.clips.shrink_to_fit();
        self.region.shrink_to_fit();
        if let Some(draws) = &mut self.gpu_draws {
            draws.trim_capacity();
        }
    }

    /// Paints at `scale` from here until `unscale`: a part of the frame scaled apart from the rest (popup menus, spec:
    /// ui/ui-scaling.md §1). Logical px become `scale` device px; the clips keep their device bounds.
    pub fn rescale(&mut self, scale: f32) -> Rescaled {
        let old = Rescaled {
            scale: self.scale,
            clips: self.clips.clone(),
        };
        let k = self.scale / scale;
        for c in &mut self.clips {
            *c = Rect::new(c.x * k, c.y * k, c.w * k, c.h * k);
        }
        self.scale = scale;
        old
    }

    /// Back to the scale and clips `rescale` replaced.
    pub fn unscale(&mut self, old: Rescaled) {
        self.scale = old.scale;
        self.clips = old.clips;
    }

    /// Device pixels per logical pixel (1.5 at 150 %).
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Logical size.
    pub fn size(&self) -> (f32, f32) {
        let (w, h) = self.viewport_size();
        (w as f32 / self.scale, h as f32 / self.scale)
    }

    fn viewport_size(&self) -> (u32, u32) {
        let (w, h) = self
            .viewport
            .unwrap_or((self.pixmap.width(), self.pixmap.height()));
        (w.min(self.pixmap.width()), h.min(self.pixmap.height()))
    }

    /// Render into the top-left `width` by `height` device pixels of a reusable canvas.
    /// The viewport remains in force across `begin_frame` and is restored when the closure ends.
    pub fn with_viewport<R>(
        &mut self,
        width: u32,
        height: u32,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        struct Scope<'a> {
            canvas: &'a mut Canvas,
            viewport: Option<(u32, u32)>,
            clips: Vec<Rect>,
            region: Vec<(i32, i32, i32, i32)>,
            cover: Option<(i32, i32, i32, i32)>,
            drawn: Option<(i32, i32, i32, i32)>,
        }
        impl Drop for Scope<'_> {
            fn drop(&mut self) {
                self.canvas.viewport = self.viewport;
                self.canvas.clips = std::mem::take(&mut self.clips);
                self.canvas.region = std::mem::take(&mut self.region);
                self.canvas.cover = self.cover;
                let painted = self.canvas.drawn.take();
                self.canvas.drawn = self.drawn;
                if let Some((x0, y0, x1, y1)) = painted {
                    self.canvas.mark(x0, y0, x1, y1);
                }
            }
        }
        let (w, h) = self.viewport_size();
        let viewport = self.viewport.replace((width.min(w), height.min(h)));
        let clips = std::mem::take(&mut self.clips);
        let region = std::mem::take(&mut self.region);
        let cover = self.cover.take();
        let drawn = self.drawn.take();
        let scope = Scope {
            canvas: self,
            viewport,
            clips,
            region,
            cover,
            drawn,
        };
        draw(&mut *scope.canvas)
    }

    /// Current clip in logical pixels.
    pub fn clip_rect(&self) -> Rect {
        self.clips.last().copied().unwrap_or_else(|| {
            let (w, h) = self.size();
            Rect::new(0.0, 0.0, w, h)
        })
    }

    /// Restrict painting to `r` (intersected with the current clip) until `pop_clip`.
    pub fn push_clip(&mut self, r: Rect) {
        let r = r.intersect(&self.clip_rect());
        self.clips.push(r);
    }

    pub fn pop_clip(&mut self) {
        self.clips.pop();
    }

    /// Device-pixel bounds of the innermost clip: (x0, y0, x1, y1), end-exclusive.
    fn top_px(&self) -> (i32, i32, i32, i32) {
        let c = self.clip_rect();
        let s = self.scale;
        (
            ((c.x * s).round() as i32).max(0),
            ((c.y * s).round() as i32).max(0),
            ((c.right() * s).round() as i32).min(self.pixmap.width() as i32),
            ((c.bottom() * s).round() as i32).min(self.pixmap.height() as i32),
        )
    }

    /// Number of device rects drawing goes to (`clip_at`): one per rect of the frame's damage region.
    fn clip_count(&self) -> usize {
        self.region.len().max(1)
    }

    /// Device rect `i` drawing goes to: the innermost clip cut by damage rect `i` (may be empty).
    fn clip_at(&self, i: usize) -> (i32, i32, i32, i32) {
        let t = self.top_px();
        match self.region.get(i) {
            Some(&(x0, y0, x1, y1)) => (t.0.max(x0), t.1.max(y0), t.2.min(x1), t.3.min(y1)),
            None => t,
        }
    }

    /// Bounding box of every rect drawing goes to (x0 >= x1 when there is none).
    fn clip_bounds(&self) -> (i32, i32, i32, i32) {
        (0..self.clip_count())
            .map(|i| self.clip_at(i))
            .filter(|c| c.0 < c.2 && c.1 < c.3)
            .fold((i32::MAX, i32::MAX, i32::MIN, i32::MIN), |b, c| {
                (b.0.min(c.0), b.1.min(c.1), b.2.max(c.2), b.3.max(c.3))
            })
    }

    /// Whether the device rect `[x0, x1) x [y0, y1)` reaches any rect drawing goes to.
    fn reaches(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
        (0..self.clip_count()).any(|i| {
            let c = self.clip_at(i);
            c.0 < c.2 && c.1 < c.3 && x0 < c.2 && x1 > c.0 && y0 < c.3 && y1 > c.1
        })
    }

    /// Record that device pixels `[x0, x1) x [y0, y1)` were drawn.
    fn mark(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        self.drawn = Some(match self.drawn {
            Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
            None => (x0, y0, x1, y1),
        });
    }

    /// Logical bounds of everything drawn since the last call (None = nothing), then start over. The app uses it to
    /// learn where each view paints, so a repaint that misses a view can skip it.
    pub fn take_drawn(&mut self) -> Option<Rect> {
        let (x0, y0, x1, y1) = self.drawn.take()?;
        let k = self.scale;
        Some(Rect::new(
            x0 as f32 / k,
            y0 as f32 / k,
            (x1 - x0) as f32 / k,
            (y1 - y0) as f32 / k,
        ))
    }

    /// Start learning where a view inside another one draws: hands back what was drawn so far, for `end_drawn`.
    pub fn begin_drawn(&mut self) -> Option<(i32, i32, i32, i32)> {
        self.drawn.take()
    }

    /// End a view started with `begin_drawn`: the logical bounds it drew (as `take_drawn`). The bounds from before
    /// it come back, grown by these, so the view around it still learns what it drew.
    pub fn end_drawn(&mut self, before: Option<(i32, i32, i32, i32)>) -> Option<Rect> {
        let mine = std::mem::replace(&mut self.drawn, before);
        let (x0, y0, x1, y1) = mine?;
        self.mark(x0, y0, x1, y1);
        let k = self.scale;
        Some(Rect::new(
            x0 as f32 / k,
            y0 as f32 / k,
            (x1 - x0) as f32 / k,
            (y1 - y0) as f32 / k,
        ))
    }

    /// Whether anything drawn inside `r` (logical) would reach the current clip: views skip invisible work with it.
    pub fn visible(&self, r: Rect) -> bool {
        let k = self.scale;
        let (x0, y0) = ((r.x * k).floor() as i32, (r.y * k).floor() as i32);
        let (x1, y1) = (
            (r.right() * k).ceil() as i32,
            (r.bottom() * k).ceil() as i32,
        );
        self.reaches(x0, y0, x1, y1)
    }

    /// Start a frame. With `damage`, everything is clipped to that rectangle (the rest of the
    /// canvas keeps last frame's pixels) and primitives outside it are skipped outright.
    pub fn begin_frame(&mut self, damage: Option<Rect>) {
        match damage {
            Some(d) => self.begin_region(&[d]),
            None => {
                self.clips.clear();
                self.region.clear();
                self.cover = None;
            }
        }
    }

    /// Start a frame clipped to several rectangles at once (one paint for damage in separate places: a playhead,
    /// the clock and some meters). The rects become disjoint, so no pixel is drawn twice: overlapping rects merge
    /// when their bounding box costs little more, else the newer one is cut around the other (rects meeting at a
    /// fractional edge share a device pixel column; merging a scroll bar and a grid strip that way would repaint
    /// the whole grid).
    pub fn begin_region(&mut self, damage: &[Rect]) {
        self.clips.clear();
        self.region.clear();
        self.cover = None;
        type R = (i32, i32, i32, i32);
        let area = |r: &R| i64::from(r.2 - r.0) * i64::from(r.3 - r.1);
        let slack = (2048.0 * self.scale * self.scale) as i64;
        let mut todo: Vec<R> = damage
            .iter()
            .rev()
            .map(|d| self.device_rect(*d))
            .filter(|&(_, _, w, h)| w > 0 && h > 0)
            .map(|(x, y, w, h)| (x as i32, y as i32, (x + w) as i32, (y + h) as i32))
            .collect();
        let mut rs: Vec<R> = Vec::with_capacity(todo.len());
        while let Some(r) = todo.pop() {
            let Some(i) = rs
                .iter()
                .position(|o| o.0 < r.2 && o.2 > r.0 && o.1 < r.3 && o.3 > r.1)
            else {
                rs.push(r);
                continue;
            };
            let o = rs[i];
            let u = (r.0.min(o.0), r.1.min(o.1), r.2.max(o.2), r.3.max(o.3));
            if area(&u) <= area(&o) + area(&r) + slack {
                rs.swap_remove(i);
                todo.push(u);
                continue;
            }
            // The parts of `r` outside `o`: the full-width bands above and below it, then the sides.
            let (y0, y1) = (r.1.max(o.1), r.3.min(o.3));
            let parts = [
                (r.0, r.1, r.2, o.1),
                (r.0, o.3, r.2, r.3),
                (r.0, y0, o.0, y1),
                (o.2, y0, r.2, y1),
            ];
            todo.extend(parts.into_iter().filter(|p| p.0 < p.2 && p.1 < p.3));
        }
        // Nothing to paint: one empty rect (an empty region means the whole canvas).
        self.region = if rs.is_empty() {
            vec![(0, 0, 0, 0)]
        } else {
            rs
        };
    }

    /// The frame's damage region (`begin_region`) in logical pixels: disjoint rects; empty = the whole canvas.
    pub fn region(&self) -> Vec<Rect> {
        let k = self.scale;
        self.region
            .iter()
            .filter(|r| r.0 < r.2 && r.1 < r.3)
            .map(|r| {
                Rect::new(
                    r.0 as f32 / k,
                    r.1 as f32 / k,
                    (r.2 - r.0) as f32 / k,
                    (r.3 - r.1) as f32 / k,
                )
            })
            .collect()
    }

    /// Promise that `r` will be painted over opaquely before the frame ends; until `set_cover(None)`, rect fills
    /// leave it alone (a window background under the grid that covers it, the workspace under a maximized window).
    /// Saves filling those pixels twice; the caller must really cover all of `r`.
    pub fn set_cover(&mut self, r: Option<Rect>) {
        self.cover = r.map(|r| {
            // The same rounding as a clip to `r`, which the covering paint is drawn through.
            let k = self.scale;
            (
                (r.x * k).round() as i32,
                (r.y * k).round() as i32,
                (r.right() * k).round() as i32,
                (r.bottom() * k).round() as i32,
            )
        });
    }

    /// Move the pixels inside `r` by `dx`, `dy` whole device pixels (a scrolled view keeps what it already drew).
    /// `r` is rounded like a clip to it ([`shift_area`]); pixels moved past it are dropped, and the strip they leave
    /// behind keeps its old pixels for the caller to repaint. The device pixels wholly inside a `keep` rect
    /// ([`keep_area`]: a window drawn over the view) stay where they are.
    pub fn shift(&mut self, r: Rect, dx: i32, dy: i32, keep: &[Rect]) {
        let size = self.viewport_size();
        let area = shift_area(r, self.scale, size);
        let keep: Vec<_> = keep
            .iter()
            .map(|k| keep_area(*k, self.scale, size))
            .collect();
        let stride = self.pixmap.width() as usize;
        shift_pixels(self.pixmap.pixels_mut(), stride, area, dx, dy, &keep);
    }

    /// Logical bounds of what drawing can reach now (the clip cut by the frame's region), or None: views cull work
    /// outside it (a waveform built for a strip that scrolled in, not for the whole clip).
    pub fn paint_bounds(&self) -> Option<Rect> {
        let (x0, y0, x1, y1) = self.clip_bounds();
        let k = self.scale;
        (x0 < x1 && y0 < y1).then(|| {
            Rect::new(
                x0 as f32 / k,
                y0 as f32 / k,
                (x1 - x0) as f32 / k,
                (y1 - y0) as f32 / k,
            )
        })
    }

    /// The separate damaged areas inside `bounds` and the current clip, in logical pixels.
    /// Use these for expensive content so unrelated damage does not expand the work.
    pub fn paint_regions_in(&self, bounds: Rect) -> impl Iterator<Item = Rect> + '_ {
        let scale = self.scale;
        (0..self.clip_count()).filter_map(move |i| {
            let (x0, y0, x1, y1) = self.clip_at(i);
            if x0 >= x1 || y0 >= y1 {
                return None;
            }
            let region = Rect::new(
                x0 as f32 / scale,
                y0 as f32 / scale,
                (x1 - x0) as f32 / scale,
                (y1 - y0) as f32 / scale,
            )
            .intersect(&bounds);
            (!region.is_empty()).then_some(region)
        })
    }

    pub fn clear(&mut self, c: Color) {
        let (w, h) = self.size();
        self.fill_rect(Rect::new(0.0, 0.0, w, h), c);
    }

    /// True when `b` (logical, padded by `pad`) lies entirely outside the current clip.
    fn outside(&self, b: tiny_skia::Rect, pad: f32) -> bool {
        !self.visible(Rect::new(
            b.left() - pad,
            b.top() - pad,
            b.width() + 2.0 * pad,
            b.height() + 2.0 * pad,
        ))
    }

    /// Device-pixel rectangle of a logical one, clamped to the canvas: (x, y, w, h).
    pub fn device_rect(&self, r: Rect) -> (usize, usize, usize, usize) {
        let k = self.scale;
        let (w, h) = self.viewport_size();
        let x0 = ((r.x * k).floor().max(0.0) as usize).min(w as usize);
        let y0 = ((r.y * k).floor().max(0.0) as usize).min(h as usize);
        let x1 = ((r.right() * k).ceil().max(0.0) as usize).min(w as usize);
        let y1 = ((r.bottom() * k).ceil().max(0.0) as usize).min(h as usize);
        (x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0))
    }

    /// Axis-aligned rectangle, snapped to device pixels. Bypasses the path rasterizer.
    pub fn fill_rect(&mut self, r: Rect, c: Color) {
        self.record_rect(r, 0.0, c, None);
        self.fill_rect_vgrad(r, c, c);
    }

    /// Starts a new backend-neutral GPU draw list for the next painted frame.
    pub fn begin_gpu_draws(&mut self) {
        let frame = FrameInfo::new(self.pixmap.width(), self.pixmap.height(), self.scale)
            .expect("canvas dimensions and scale are valid");
        let draws = self.gpu_draws.get_or_insert_with(|| DrawList::new(frame));
        draws.clear();
    }

    /// Replaces the frame metadata after DPI or target resize.
    pub fn reset_gpu_draw_frame(&mut self) {
        let w = self.pixmap.width();
        let h = self.pixmap.height();
        if self.gpu_draws.is_some()
            && let Ok(frame) = FrameInfo::new(w, h, self.scale)
        {
            self.gpu_draws = Some(DrawList::new(frame));
        }
    }

    /// Takes the GPU-native primitive commands recorded during the last paint.
    pub fn take_gpu_draws(&mut self) -> DrawList {
        let w = self.pixmap.width();
        let h = self.pixmap.height();
        self.gpu_draws.take().unwrap_or_else(|| {
            let frame = FrameInfo::new(w, h, self.scale)
                .unwrap_or_else(|_| FrameInfo::new(1, 1, 1.0).expect("valid fallback frame"));
            DrawList::new(frame)
        })
    }

    fn record_rect(&mut self, r: Rect, radius: f32, fill: Color, border: Option<DrawBorder>) {
        if self.gpu_draws.is_none() {
            return;
        }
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
            let _ = self
                .gpu_draws
                .as_mut()
                .expect("GPU draw capture is enabled")
                .push_rounded_rect(r, radius, fill, border, 1.0, clip);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn scoped_viewport_survives_begin_frame_and_restores_the_canvas() {
        let mut c = Canvas::new(20, 12, 2.0).unwrap();
        c.clear(Color::rgb(0x0000ff));
        c.push_clip(Rect::new(1.0, 1.0, 4.0, 3.0));
        let clip = c.clip_rect();
        c.with_viewport(8, 6, |c| {
            assert_eq!(c.size(), (4.0, 3.0));
            c.begin_frame(None);
            assert_eq!(c.clip_rect(), Rect::new(0.0, 0.0, 4.0, 3.0));
            c.clear(Color::rgb(0xff0000));
            c.with_viewport(2, 2, |c| {
                c.begin_frame(None);
                c.clear(Color::rgb(0x00ff00));
            });
            assert_eq!(c.size(), (4.0, 3.0));
        });
        assert_eq!(c.size(), (10.0, 6.0));
        assert_eq!(c.clip_rect(), clip);
        let mut pixels = vec![0; 20 * 12];
        c.copy_to_xrgb(&mut pixels);
        assert_eq!(pixels[0], 0x00ff00);
        assert_eq!(pixels[2], 0xff0000);
        assert_eq!(pixels[6 * 20], 0x0000ff);
        assert_eq!(pixels[8], 0x0000ff);
    }

    #[test]
    fn scoped_viewport_restores_state_after_unwinding() {
        let mut c = Canvas::new(20, 12, 1.0).unwrap();
        c.fill_rect(Rect::new(15.0, 8.0, 2.0, 2.0), Color::rgb(0xffffff));
        c.push_clip(Rect::new(1.0, 1.0, 4.0, 3.0));
        let clip = c.clip_rect();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            c.with_viewport(8, 6, |c| {
                c.begin_frame(None);
                c.fill_rect(Rect::new(0.0, 0.0, 2.0, 2.0), Color::rgb(0xffffff));
                panic!("test viewport cleanup");
            });
        }));
        assert!(result.is_err());
        assert_eq!(c.size(), (20.0, 12.0));
        assert_eq!(c.clip_rect(), clip);
        assert_eq!(c.take_drawn(), Some(Rect::new(0.0, 0.0, 17.0, 10.0)));
    }

    #[test]
    fn pitch_drag_holds_semitones_and_releases_to_intermediate_cents() {
        use super::magnetic_pitch;
        for anchor in [-1200.0, -300.0, 0.0, 100.0, 1200.0] {
            assert_eq!(magnetic_pitch(anchor, 0.0, 1200.0), anchor);
        }
        assert_eq!(magnetic_pitch(0.0, 103.0, 1200.0), 100.0);
        assert_eq!(magnetic_pitch(0.0, -103.0, 1200.0), -100.0);
        assert_eq!(magnetic_pitch(0.0, 129.0, 1200.0), 100.0);
        assert_eq!(magnetic_pitch(0.0, -129.0, 1200.0), -100.0);
        for anchor in (-1100..=1100).step_by(100) {
            let anchor = anchor as f32;
            for offset in [-29.0, 0.0, 29.0] {
                assert_eq!(magnetic_pitch(0.0, anchor + offset, 1200.0), anchor);
            }
        }
        let between = magnetic_pitch(0.0, 140.0, 1200.0);
        assert!(between > 100.0 && between < 140.0);
        assert_eq!(magnetic_pitch(1200.0, 100.0, 1200.0), 1200.0);
        for start in [-113.5, -99.0, 4.0, 112.0, 150.0] {
            assert!((magnetic_pitch(start, 0.0, 1200.0) - start).abs() < 0.001);
        }
    }

    #[test]
    fn magnetic_detent_holds_anchor_and_releases_smoothly() {
        use super::magnetic_detent;
        let (anchor, hold, edge) = (0.5, 0.025, 0.045);
        assert_eq!(magnetic_detent(anchor, 0.0, anchor, hold, edge), anchor);
        assert_eq!(
            magnetic_detent(anchor, hold * 0.8, anchor, hold, edge),
            anchor
        );
        assert_eq!(
            magnetic_detent(anchor, -hold * 0.8, anchor, hold, edge),
            anchor
        );
        let mid = magnetic_detent(anchor, 0.035, anchor, hold, edge);
        assert!(mid > anchor && mid < anchor + 0.035);
        assert!((magnetic_detent(anchor, 0.1, anchor, hold, edge) - 0.6).abs() < 1e-6);
        let near = anchor + 0.015;
        assert!((magnetic_detent(near, 0.0, anchor, hold, edge) - near).abs() < 1e-6);
    }
    use super::*;

    #[test]
    fn gpu_draw_capture_is_opt_in() {
        let mut c = Canvas::new(32, 24, 1.0).expect("create test canvas");
        c.fill_rect(Rect::new(1.0, 1.0, 8.0, 8.0), Color::rgb(0xff0000));
        assert!(
            c.take_gpu_draws().is_empty(),
            "CPU-only frames must not collect GPU commands"
        );

        c.begin_gpu_draws();
        c.fill_rect(Rect::new(1.0, 1.0, 8.0, 8.0), Color::rgb(0xff0000));
        assert_eq!(c.take_gpu_draws().len(), 1);
    }

    /// The UI face's capitals are centred on its text cell, so `cap_mid` is half the line height (within the pixel
    /// rounding of the cell): `text_mid` and a cell centred on the same line put a label in the same place.
    #[test]
    fn caps_are_centred_on_the_text_cell() {
        let mut c = Canvas::new(10, 10, 2.0).expect("create test canvas");
        for size in [10u16, 12, 13, 14, 15, 17, 21] {
            let f = Font::new(size);
            let (caps, cell) = (c.cap_mid(f), c.line_height(f) / 2.0);
            assert!(
                (caps - cell).abs() <= 1.0,
                "size {size}: caps' middle {caps}, cell's middle {cell}"
            );
        }
    }

    /// A layer at 0 shows what was there, at 1 what was painted, in between a mix; only the damage region changes.
    #[test]
    fn layers_fade_what_is_painted() {
        let mut c = Canvas::new(10, 4, 1.0).expect("create test canvas");
        let px = |c: &Canvas, x: usize| c.pixmap.data()[x * 4];
        c.fill_rect(Rect::new(0.0, 0.0, 10.0, 4.0), Color::rgb(0x000000));
        for (alpha, want) in [(0.0, 0), (1.0, 200), (0.5, 100)] {
            c.fill_rect(Rect::new(0.0, 0.0, 10.0, 4.0), Color::rgb(0x000000));
            let l = c.begin_layer(Rect::new(0.0, 0.0, 10.0, 4.0), false);
            c.fill_rect(Rect::new(0.0, 0.0, 10.0, 4.0), Color::rgb(0xc80000));
            c.end_layer(l, alpha);
            assert_eq!(px(&c, 3), want, "alpha {alpha}");
        }
        // Only the region: a pixel outside it keeps the painted value (the layer can't reach it to fade it).
        c.fill_rect(Rect::new(0.0, 0.0, 10.0, 4.0), Color::rgb(0x000000));
        c.begin_region(&[Rect::new(0.0, 0.0, 5.0, 4.0)]);
        let l = c.begin_layer(Rect::new(0.0, 0.0, 10.0, 4.0), false);
        c.fill_rect(Rect::new(0.0, 0.0, 10.0, 4.0), Color::rgb(0xc80000));
        c.end_layer(l, 0.5);
        assert_eq!((px(&c, 2), px(&c, 7)), (100, 0));
    }

    /// A cleared layer becomes a picture of what was painted on it; the frame gets back what was under it; the
    /// picture drawn turned half a turn about its centre lands mirrored, and drawn at an opacity mixes.
    #[test]
    fn sprites_are_taken_and_turned() {
        let mut c = Canvas::new(20, 10, 1.0).expect("create test canvas");
        let px = |c: &Canvas, x: usize, y: usize| -> [u8; 4] {
            c.pixmap.data()[(y * 20 + x) * 4..][..4].try_into().unwrap()
        };
        c.fill_rect(Rect::new(0.0, 0.0, 20.0, 10.0), Color::rgb(0x102030));
        let l = c.begin_layer(Rect::new(4.0, 2.0, 8.0, 4.0), true);
        assert_eq!(px(&c, 5, 3), [0, 0, 0, 0], "cleared");
        c.fill_rect(Rect::new(4.0, 2.0, 2.0, 4.0), Color::rgb(0xff0000));
        let s = c.take_layer(l).expect("a picture");
        assert_eq!(
            (px(&c, 5, 3), s.size(1.0)),
            ([0x10, 0x20, 0x30, 255], (8.0, 4.0)),
            "back as it was"
        );
        // Half a turn about the picture's centre (8, 4): the red strip at x 4..6 lands at x 10..12.
        let b = c.sprite(&s, 8.0, 4.0, std::f32::consts::PI, 1.0, 0.0, 0.0, 1.0);
        assert!(b.x <= 4.0 && b.right() >= 12.0, "{b:?}");
        assert_eq!(px(&c, 11, 3)[..3], [255, 0, 0]);
        assert_eq!(
            px(&c, 5, 3)[..3],
            [0x10, 0x20, 0x30],
            "the transparent part leaves the frame alone"
        );
        // Moved 4 px left at half opacity: the strip lands at x 0..2, half over the background.
        c.sprite(&s, 8.0, 4.0, 0.0, 1.0, -4.0, 0.0, 0.5);
        let p = px(&c, 1, 3);
        assert!((130..=140).contains(&p[0]) && p[3] == 255, "{p:?}");
    }

    #[test]
    fn present_copy_is_xrgb() {
        let mut c = Canvas::new(7, 3, 1.0).expect("create test canvas");
        c.fill_rect(Rect::new(0.0, 0.0, 7.0, 3.0), Color::rgb(0x123456));
        c.fill_rect(Rect::new(2.0, 1.0, 3.0, 1.0), Color::rgb(0xfedcba));
        let mut out = vec![0u32; 9 * 4];
        c.copy_region_to_xrgb_at(&mut out, 9, (1, 0, 5, 3), (2, 1));
        assert_eq!(out[9 + 3], 0x123456, "row 0 -> out row 1, x 1 -> 3");
        assert_eq!(out[2 * 9 + 4], 0xfedcba);
        assert_eq!(out[2 * 9 + 2], 0, "left of the copied region");
        assert_eq!(out[0], 0);
    }

    /// `rescale` paints at another scale inside the same clip (device bounds); `unscale` comes back.
    #[test]
    fn rescale_paints_at_another_scale() {
        let mut c = Canvas::new(20, 10, 1.0).expect("create test canvas");
        let px = |c: &Canvas, x: usize, y: usize| c.pixmap.data()[(y * 20 + x) * 4];
        c.push_clip(Rect::new(0.0, 0.0, 6.0, 10.0));
        let old = c.rescale(2.0);
        assert_eq!(
            (c.size(), c.clip_rect()),
            ((10.0, 5.0), Rect::new(0.0, 0.0, 3.0, 5.0))
        );
        c.fill_rect(Rect::new(1.0, 1.0, 4.0, 1.0), Color::rgb(0xff0000));
        c.unscale(old);
        assert_eq!(
            (c.scale, c.clip_rect()),
            (1.0, Rect::new(0.0, 0.0, 6.0, 10.0))
        );
        assert_eq!(
            [
                px(&c, 2, 2),
                px(&c, 5, 3),
                px(&c, 6, 2),
                px(&c, 1, 2),
                px(&c, 2, 4)
            ],
            [255, 255, 0, 0, 0],
            "device 2..6 x 2..4, cut at 6"
        );
    }

    /// `shift` moves the pixels of its area by whole device pixels in any direction (overlapping copies included),
    /// leaves the strip it uncovers, everything outside the area and the kept pixels alone, and rounds the area like a
    /// clip (kept areas inwards).
    #[test]
    fn shift_moves_an_area() {
        let (w, h) = (23u32, 17u32);
        let px = |c: &Canvas, x: i32, y: i32| -> [u8; 4] {
            let i = (y as usize * w as usize + x as usize) * 4;
            c.pixmap.data()[i..i + 4].try_into().unwrap()
        };
        // Every pixel a different colour.
        let paint = |c: &mut Canvas| {
            for (i, p) in c
                .pixmap
                .data_mut()
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                p.copy_from_slice(&[(i % 251) as u8, (i / 251) as u8, (i * 7 % 253) as u8, 255]);
            }
        };
        for scale in [1.0f32, 1.5] {
            let mut c = Canvas::new(w, h, scale).expect("create test canvas");
            // At 150 % the area (3.4, 2.2)-(13.4, 12.2) rounds to device (5, 3)-(20, 18), cut to the canvas.
            let r = Rect::new(3.4, 2.2, 10.0, 10.0);
            let (x0, y0, x1, y1) = shift_area(r, scale, (w, h));
            assert!(x1 <= w as i32 && y1 <= h as i32 && x0 < x1 && y0 < y1);
            // A window inside the area and one reaching out of it.
            let keeps = [Rect::new(6.3, 5.6, 4.0, 3.0), Rect::new(1.2, 9.5, 5.0, 4.4)];
            let kept: Vec<_> = keeps.iter().map(|k| keep_area(*k, scale, (w, h))).collect();
            let cases = [
                (3, 0),
                (-4, 0),
                (0, 2),
                (0, -5),
                (2, -3),
                (-1, 4),
                (30, 0),
                (0, 0),
            ];
            for ((dx, dy), keep) in cases
                .into_iter()
                .flat_map(|d| [(d, &[][..]), (d, &keeps[..])])
            {
                let kept = if keep.is_empty() { &[][..] } else { &kept[..] };
                paint(&mut c);
                let before = c.pixmap.clone();
                let old = |x: i32, y: i32| -> [u8; 4] {
                    let i = (y as usize * w as usize + x as usize) * 4;
                    before.data()[i..i + 4].try_into().unwrap()
                };
                // A window buffer holding the canvas (wider, at an offset) follows it with the same move.
                let (bw, off) = (w as usize + 3, (2usize, 1usize));
                let mut buf = vec![0u32; bw * (h as usize + 2)];
                c.copy_region_to_xrgb_at(&mut buf, bw, (0, 0, w as usize, h as usize), off);
                c.shift(r, dx, dy, keep);
                let at = |k: &(i32, i32, i32, i32)| (k.0 + 2, k.1 + 1, k.2 + 2, k.3 + 1);
                shift_pixels(
                    &mut buf,
                    bw,
                    (x0 + 2, y0 + 1, x1 + 2, y1 + 1),
                    dx,
                    dy,
                    &kept.iter().map(at).collect::<Vec<_>>(),
                );
                let mut fresh = vec![0u32; bw * (h as usize + 2)];
                c.copy_region_to_xrgb_at(&mut fresh, bw, (0, 0, w as usize, h as usize), off);
                assert!(
                    buf == fresh,
                    "scale {scale} shift ({dx}, {dy}): the buffer follows the canvas"
                );
                for y in 0..h as i32 {
                    for x in 0..w as i32 {
                        let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
                        let (sx, sy) = (x - dx, y - dy);
                        let from_inside = (x0..x1).contains(&sx) && (y0..y1).contains(&sy);
                        let still = kept
                            .iter()
                            .any(|k| (k.0..k.2).contains(&x) && (k.1..k.3).contains(&y));
                        let want = if inside && from_inside && !still {
                            old(sx, sy)
                        } else {
                            old(x, y)
                        };
                        assert_eq!(
                            px(&c, x, y),
                            want,
                            "scale {scale} shift ({dx}, {dy}) at ({x}, {y})"
                        );
                    }
                }
            }
        }
    }

    /// `paint_bounds` is the clip cut by the frame's region, in logical pixels.
    #[test]
    fn paint_bounds_follow_the_region() {
        let mut c = Canvas::new(100, 80, 2.0).expect("create test canvas");
        assert_eq!(c.paint_bounds(), Some(Rect::new(0.0, 0.0, 50.0, 40.0)));
        c.begin_region(&[
            Rect::new(10.0, 5.0, 4.0, 3.0),
            Rect::new(30.0, 20.0, 2.0, 2.0),
        ]);
        assert_eq!(c.paint_bounds(), Some(Rect::new(10.0, 5.0, 22.0, 17.0)));
        c.push_clip(Rect::new(0.0, 0.0, 12.0, 40.0));
        assert_eq!(c.paint_bounds(), Some(Rect::new(10.0, 5.0, 2.0, 3.0)));
        c.pop_clip();
        c.push_clip(Rect::new(40.0, 0.0, 5.0, 5.0));
        assert_eq!(c.paint_bounds(), None);
    }

    #[test]
    fn paint_regions_in_excludes_unrelated_damage_and_gaps() {
        let mut c = Canvas::new(1600, 800, 2.0).unwrap();
        c.begin_region(&[
            Rect::new(10.0, 5.0, 30.0, 10.0),
            Rect::new(400.0, 100.0, 12.0, 200.0),
            Rect::new(700.0, 100.0, 12.0, 200.0),
        ]);
        let body = Rect::new(0.0, 120.0, 800.0, 20.0);
        assert_eq!(
            c.paint_regions_in(body).collect::<Vec<_>>(),
            [
                Rect::new(400.0, 120.0, 12.0, 20.0),
                Rect::new(700.0, 120.0, 12.0, 20.0)
            ]
        );
        c.push_clip(Rect::new(695.0, 0.0, 10.0, 400.0));
        assert_eq!(
            c.paint_regions_in(body).collect::<Vec<_>>(),
            [Rect::new(700.0, 120.0, 5.0, 20.0)]
        );
    }

    #[test]
    fn coverage_blend_matches_the_formula() {
        let mut seed = 777u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as u8
        };
        for a in [0u8, 1, 64, 127, 128, 200, 254, 255] {
            for n in 0..14 {
                let c = Color {
                    r: next(),
                    g: next(),
                    b: next(),
                    a,
                };
                // Coverage with zeros, full and partial values.
                let cov: Vec<u8> = (0..n)
                    .map(|i| match i % 5 {
                        0 => 0,
                        1 => 255,
                        _ => next(),
                    })
                    .collect();
                let row: Vec<[u8; 4]> = (0..n).map(|_| [next(), next(), next(), 255]).collect();
                let mut got = row.clone();
                blend_cov_row(&mut got, &cov, c);
                for ((g, d), &cv) in got.iter().zip(&row).zip(&cov) {
                    let al = (u32::from(cv) * u32::from(a) + 127) / 255;
                    let mix = |s: u8, d: u8| {
                        ((u32::from(s) * al + u32::from(d) * (255 - al) + 127) / 255) as u8
                    };
                    let want = if cv == 0 {
                        *d
                    } else {
                        [mix(c.r, d[0]), mix(c.g, d[1]), mix(c.b, d[2]), 255]
                    };
                    assert_eq!(*g, want, "alpha {a}, coverage {cv}");
                }
            }
        }
    }

    /// On a cleared layer both blends leave proper premultiplied pixels, in every row length: some go through SSE2 on
    /// x86-64, and the scalar code is all there is elsewhere. Without alpha, a sprite taken from the layer loses them.
    #[test]
    fn blends_keep_alpha_on_a_cleared_layer() {
        let c = Color {
            r: 200,
            g: 100,
            b: 50,
            a: 128,
        };
        for n in 0..14 {
            let mut row = vec![0u32; n];
            blend_row(&mut row, c);
            for p in &row {
                let [r, g, b, a] = p.to_ne_bytes();
                assert_eq!(a, 128, "fill, {n} pixels");
                assert_eq!((r, g, b), (100, 50, 25), "fill, {n} pixels");
            }
            let cov = vec![255u8; n];
            let mut row = vec![[0u8; 4]; n];
            blend_cov_row(&mut row, &cov, c);
            for p in &row {
                assert_eq!(p[3], 128, "coverage, {n} pixels");
                assert_eq!(&p[..3], &[100, 50, 25], "coverage, {n} pixels");
            }
        }
    }

    /// A small rounded card painted on a cleared layer, taken and drawn back, looks as it does painted straight on the
    /// frame: the drag tag and the menus are drawn this way.
    #[test]
    fn a_small_shape_comes_back_from_a_cleared_layer() {
        let mut direct = Canvas::new(60, 40, 1.0).expect("create test canvas");
        let mut layered = Canvas::new(60, 40, 1.0).expect("create test canvas");
        let card = Rect::new(8.0, 8.0, 41.0, 21.0);
        for c in [&mut direct, &mut layered] {
            c.fill_rect(Rect::new(0.0, 0.0, 60.0, 40.0), Color::rgb(0x204060));
        }
        direct.fill_rrect(card, 4.0, Color::rgb(0xc0d0e0));
        let l = layered.begin_layer(Rect::new(0.0, 0.0, 60.0, 40.0), true);
        layered.fill_rrect(card, 4.0, Color::rgb(0xc0d0e0));
        let sprite = layered.take_layer(l).expect("a picture");
        layered.sprite(&sprite, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0);
        for y in 0..40 {
            for x in 0..60 {
                let (a, b) = (
                    direct.pixmap.pixel(x, y).expect("in"),
                    layered.pixmap.pixel(x, y).expect("in"),
                );
                assert_eq!(b.alpha(), 255, "({x}, {y})");
                for (p, q) in [
                    (a.red(), b.red()),
                    (a.green(), b.green()),
                    (a.blue(), b.blue()),
                ] {
                    assert!(p.abs_diff(q) <= 2, "({x}, {y}): {a:?} and {b:?}");
                }
            }
        }
    }

    /// A layer shown at an opacity under a small repaint keeps only what that repaint can change, and shows it right.
    #[test]
    fn a_big_layer_under_a_small_repaint_keeps_little() {
        let mut c = Canvas::new(100, 100, 1.0).expect("create test canvas");
        c.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0), Color::rgb(0x000000));
        c.begin_region(&[Rect::new(10.0, 10.0, 4.0, 4.0)]);
        let l = c.begin_layer(Rect::new(0.0, 0.0, 100.0, 100.0), false);
        assert_eq!((l.w, l.h), (4, 4));
        c.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0), Color::rgb(0xffffff));
        c.end_layer(l, 0.5);
        let inside = c.pixmap.pixel(11, 11).expect("in");
        assert!((126..=129).contains(&inside.red()), "half way: {inside:?}");
        assert_eq!(
            c.pixmap.pixel(20, 20).expect("in").red(),
            0,
            "outside the repaint"
        );
        // Nothing of it in the repaint: nothing kept, and nothing goes wrong.
        let l = c.begin_layer(Rect::new(50.0, 50.0, 10.0, 10.0), false);
        assert_eq!((l.w, l.h), (0, 0));
        c.end_layer(l, 0.5);
    }

    // spec: ui/settings-choices.md "Display: Colorful waveforms (2026-10-16)"
    /// A shape filled or stroked column by column covers the pixels the one-colour call does: with one colour the
    /// pictures are the same; with a colour per column each column has its own.
    #[test]
    fn column_colours_draw_the_same_shape() {
        let pts = [
            (3.2, 20.0),
            (9.7, 4.4),
            (18.1, 15.3),
            (29.6, 2.8),
            (33.0, 24.5),
            (12.4, 27.1),
        ];
        for scale in [1.0, 1.5] {
            let mut a = Canvas::new(40, 30, scale).expect("create test canvas");
            let mut b = Canvas::new(40, 30, scale).expect("create test canvas");
            for c in [&mut a, &mut b] {
                c.fill_rect(Rect::new(0.0, 0.0, 40.0, 30.0), Color::rgb(0x202020));
            }
            a.fill_polygon(&pts, Color::rgb(0xc0d0e0));
            a.polyline(&pts, 1.6, Color::rgb(0x405060));
            b.fill_polygon_columns(&pts, &mut |_| Color::rgb(0xc0d0e0));
            b.polyline_columns(&pts, 1.6, &mut |_| Color::rgb(0x405060));
            assert!(a.pixmap.data() == b.pixmap.data(), "scale {scale}");
        }
        let mut c = Canvas::new(40, 30, 1.0).expect("create test canvas");
        c.fill_rect(Rect::new(0.0, 0.0, 40.0, 30.0), Color::rgb(0x000000));
        c.fill_polygon_columns(
            &[(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)],
            &mut |x| {
                if x < 20.0 {
                    Color::rgb(0xff0000)
                } else {
                    Color::rgb(0x0000ff)
                }
            },
        );
        let px = |x: usize| c.pixmap.pixels()[10 * 40 + x];
        assert_eq!(
            (px(19).red(), px(19).blue(), px(20).red(), px(20).blue()),
            (255, 0, 0, 255)
        );
    }

    #[test]
    fn moved_shapes_reuse_their_coverage() {
        // The same circle 7 px further right draws the same pixels 7 px further right, from the cache.
        let mut c = Canvas::new(60, 30, 1.0).expect("create test canvas");
        c.fill_rect(Rect::new(0.0, 0.0, 60.0, 30.0), Color::rgb(0x000000));
        c.fill_circle(10.3, 12.6, 6.0, Color::rgb(0xffffff));
        let n = c.shapes.len();
        c.fill_circle(17.3, 12.6, 6.0, Color::rgb(0xffffff));
        assert_eq!(c.shapes.len(), n, "found in the cache");
        let red = |c: &Canvas, x: usize, y: usize| c.pixmap.pixels()[y * 60 + x].red();
        let mut d = Canvas::new(60, 30, 1.0).expect("create test canvas");
        d.fill_rect(Rect::new(0.0, 0.0, 60.0, 30.0), Color::rgb(0x000000));
        d.fill_circle(17.3, 12.6, 6.0, Color::rgb(0xffffff));
        for y in 0..30 {
            for x in 18..60 {
                assert!(red(&c, x, y).abs_diff(red(&d, x, y)) <= 1, "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn row_blend_matches_the_formula() {
        // Every alpha, rows of 0..11 pixels (whole SIMD chunks and leftovers), varied destinations.
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as u8
        };
        for a in 0..=255u8 {
            let c = Color {
                r: next(),
                g: next(),
                b: next(),
                a,
            };
            for n in 0..12 {
                let row: Vec<u32> = (0..n)
                    .map(|_| u32::from_ne_bytes([next(), next(), next(), 255]))
                    .collect();
                let mut got = row.clone();
                blend_row(&mut got, c);
                for (g, d) in got.iter().zip(&row) {
                    let d = d.to_ne_bytes();
                    let mix = |s: u8, d: u8| {
                        ((u32::from(s) * u32::from(a) + u32::from(d) * (255 - u32::from(a))) / 255)
                            as u8
                    };
                    assert_eq!(
                        g.to_ne_bytes(),
                        [mix(c.r, d[0]), mix(c.g, d[1]), mix(c.b, d[2]), 255],
                        "alpha {a}"
                    );
                }
            }
        }
    }

    #[test]
    fn covered_rects_are_left_for_later() {
        // A fill under a cover leaves the covered pixels; the rest is filled as without it.
        let mut c = Canvas::new(40, 30, 1.5).expect("create test canvas");
        c.fill_rect(Rect::new(0.0, 0.0, 40.0, 30.0), Color::rgb(0x000000));
        c.set_cover(Some(Rect::new(5.0, 4.0, 10.0, 8.0)));
        c.fill_rect_gradient(
            Rect::new(2.0, 2.0, 20.0, 15.0),
            Color::rgb(0x204060),
            Color::rgb(0x6080a0),
            0.0,
        );
        c.set_cover(None);
        let mut d = Canvas::new(40, 30, 1.5).expect("create test canvas");
        d.fill_rect(Rect::new(0.0, 0.0, 40.0, 30.0), Color::rgb(0x000000));
        d.fill_rect_gradient(
            Rect::new(2.0, 2.0, 20.0, 15.0),
            Color::rgb(0x204060),
            Color::rgb(0x6080a0),
            0.0,
        );
        let w = 40;
        for (i, (p, q)) in c.pixmap.pixels().iter().zip(d.pixmap.pixels()).enumerate() {
            let (x, y) = (i % w, i / w);
            let covered = (8..23).contains(&x) && (6..18).contains(&y);
            if covered {
                assert_eq!(p.red(), 0, "covered pixel {x},{y} left alone");
            } else {
                assert_eq!(p, q, "pixel {x},{y} as without a cover");
            }
        }
    }

    #[test]
    fn regions_clip_to_each_rect_once() {
        // Two overlapping damage rects: an alpha fill blends once where they overlap, nothing outside them.
        let mut c = Canvas::new(30, 10, 1.0).expect("create test canvas");
        c.fill_rect(Rect::new(0.0, 0.0, 30.0, 10.0), Color::rgb(0x000000));
        c.begin_region(&[
            Rect::new(2.0, 0.0, 10.0, 10.0),
            Rect::new(8.0, 0.0, 10.0, 10.0),
            Rect::new(25.0, 0.0, 2.0, 10.0),
        ]);
        c.fill_rect(
            Rect::new(0.0, 0.0, 30.0, 10.0),
            Color::rgb(0xffffff).with_alpha(128),
        );
        let row: Vec<u8> = c.pixmap.pixels()[..30].iter().map(|p| p.red()).collect();
        for (x, &v) in row.iter().enumerate() {
            let inside = (2..18).contains(&x) || (25..27).contains(&x);
            assert_eq!(v, if inside { 128 } else { 0 }, "x {x}: {row:?}");
        }
        assert!(
            c.visible(Rect::new(20.0, 0.0, 6.0, 1.0)) && !c.visible(Rect::new(19.0, 0.0, 5.0, 1.0))
        );
    }

    #[test]
    fn region_rects_that_barely_touch_stay_apart() {
        // A wide strip and a tall bar sharing one device column (fractional edges): no bounding box, every pixel of
        // either painted once, nothing else.
        let mut c = Canvas::new(120, 100, 1.0).expect("create test canvas");
        c.fill_rect(Rect::new(0.0, 0.0, 120.0, 100.0), Color::rgb(0x000000));
        let (strip, bar) = (
            Rect::new(10.3, 5.0, 90.0, 10.0),
            Rect::new(100.3, 0.0, 12.0, 90.0),
        );
        c.begin_region(&[strip, bar, Rect::new(40.0, 60.0, 4.0, 4.0)]);
        let reg = c.region();
        let area: f32 = reg.iter().map(|r| r.w * r.h).sum();
        assert!(area < 91.0 * 10.0 + 13.0 * 90.0 + 16.0 + 1.0, "{reg:?}");
        c.fill_rect(
            Rect::new(0.0, 0.0, 120.0, 100.0),
            Color::rgb(0xffffff).with_alpha(128),
        );
        let k = |r: Rect, x: usize, y: usize| {
            r.x.floor() as usize <= x
                && x < r.right().ceil() as usize
                && r.y as usize <= y
                && y < r.bottom() as usize
        };
        for y in 0..100 {
            for x in 0..120 {
                let inside = k(strip, x, y)
                    || k(bar, x, y)
                    || ((40..44).contains(&x) && (60..64).contains(&y));
                assert_eq!(
                    c.pixmap.pixel(x as u32, y as u32).unwrap().red(),
                    if inside { 128 } else { 0 },
                    "pixel {x},{y}"
                );
            }
        }
    }

    #[test]
    fn rect_span_is_inclusive() {
        let r = Rect::span(73.0, 361.0, 5.0, 35.0);
        assert_eq!((r.w, r.h), (289.0, 31.0));
        assert!(r.contains(361.5, 35.5) && !r.contains(362.0, 20.0));
    }

    #[test]
    fn thin_rects_keep_their_width_at_fractional_scales() {
        // 150 %: a 1 px line is 1 device px wherever it sits, 2 px is 3; wide spans still meet edge to edge.
        for i in 0..8 {
            let x = i as f32 * 7.0 + 0.5 * (i % 2) as f32;
            let (a, b) = snap_span(x, 1.0, 1.5);
            assert_eq!(b - a, 1, "1 px at {x}");
            let (a, b) = snap_span(x, 2.0, 1.5);
            assert_eq!(b - a, 3, "2 px at {x}");
        }
        assert_eq!(snap_span(10.0, 1.0, 1.75), (18, 20));
        assert_eq!(snap_span(0.0, 10.0, 1.5).1, snap_span(10.0, 10.0, 1.5).0);
        // Integer scales are unchanged: both edges rounded.
        assert_eq!(snap_span(3.0, 1.0, 2.0), (6, 8));
        assert_eq!(snap_span(0.5, 1.0, 1.0), (1, 2));
    }

    #[test]
    fn cells_tile_at_fractional_scales() {
        // 1 px columns side by side (a meter) cover every device pixel once at 150 %; thin rects would leave gaps.
        for (scale, w) in [(1.5, 30), (1.25, 25), (1.75, 35), (2.0, 40)] {
            let mut c = Canvas::new(w, 2, scale).expect("create test canvas");
            c.fill_rect(Rect::new(0.0, 0.0, 20.0, 2.0), Color::rgb(0x000000));
            for x in 0..20 {
                c.fill_cell(
                    Rect::new(x as f32, 0.0, 1.0, 1.0),
                    Color::rgb(0x808080).with_alpha(128),
                );
            }
            let row: Vec<u8> = c.pixmap.pixels()[..w as usize]
                .iter()
                .map(|p| p.red())
                .collect();
            assert!(row.iter().all(|&r| r == 64), "cells at {scale}: {row:?}");
        }
    }

    #[test]
    fn images_are_filtered_and_one_to_one_is_exact() {
        let px: Vec<u32> = (0..16)
            .map(|i| if i % 2 == 0 { 0x000000 } else { 0xffffff })
            .collect();
        let mut c = Canvas::new(16, 1, 1.0).expect("create test canvas");
        c.image(Rect::new(0.0, 0.0, 16.0, 1.0), 16, 1, &px);
        let got: Vec<u8> = c.pixmap.pixels().iter().map(|p| p.red()).collect();
        assert_eq!(
            got,
            (0..16)
                .map(|i| if i % 2 == 0 { 0 } else { 255 })
                .collect::<Vec<_>>(),
            "1:1 copies"
        );
        // At a whole-pixel offset, cut by the canvas edges: still a copy.
        let mut c = Canvas::new(8, 2, 1.0).expect("create test canvas");
        let grid: Vec<u32> = (0..12).map(|i| i * 0x0a0b0c).collect();
        c.image(Rect::new(5.0, -1.0, 4.0, 3.0), 4, 3, &grid);
        let mut out = vec![0u32; 16];
        c.copy_to_xrgb(&mut out);
        assert_eq!((out[5], out[7], out[8 + 6]), (grid[4], grid[6], grid[9]));
        // Half size: each device pixel averages a black and a white source pixel.
        let mut c = Canvas::new(8, 1, 0.5).expect("create test canvas");
        c.image(Rect::new(0.0, 0.0, 16.0, 2.0), 16, 1, &px);
        assert!(
            c.pixmap
                .pixels()
                .iter()
                .all(|p| (127..=128).contains(&p.red())),
            "box average when shrinking"
        );
        // 150 %: enlarged pixels blend, no uneven doubling.
        let mut c = Canvas::new(24, 1, 1.5).expect("create test canvas");
        c.image(Rect::new(0.0, 0.0, 16.0, 1.0), 16, 1, &px);
        assert!(
            c.pixmap
                .pixels()
                .iter()
                .any(|p| p.red() > 20 && p.red() < 235),
            "linear when enlarging"
        );
    }

    /// `resample` is `image`'s filter into a buffer: the same size copies, half size averages pairs.
    #[test]
    fn resample_filters_like_image() {
        let px: Vec<u32> = (0..16)
            .map(|i| if i % 2 == 0 { 0x000000 } else { 0xffffff })
            .collect();
        assert_eq!(resample(16, 1, &px, 16, 1), px);
        assert!(
            resample(16, 1, &px, 8, 1)
                .iter()
                .all(|&v| v == 0x808080 || v == 0x7f7f7f),
            "box average"
        );
        assert_eq!(resample(1, 1, &[0x102030], 3, 2), vec![0x102030; 6]);
        assert_eq!(resample(0, 0, &[], 2, 1), vec![0, 0]);
    }

    #[test]
    fn paints_text_and_shapes() {
        let mut c = Canvas::new(200, 50, 1.0).expect("create test canvas");
        c.clear(Color::rgb(0x000000));
        c.fill_rrect(Rect::new(5.0, 5.0, 20.0, 20.0), 3.0, Color::rgb(0xff0000));
        let w = c.text(Font::new(14), 40.0, 10.0, Color::rgb(0xffffff), "Haze");
        assert!(w > 0.0 && w < 160.0);
        assert_eq!(w, c.text_width(Font::new(14), "Haze"));
        assert!(
            c.pixmap
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] > 200 && p[1] > 200)
        );
    }
}
