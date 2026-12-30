// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Text measurement, Unicode shaping, Tabler icon drawing, and glyph coverage blitting on [`Canvas`].

use super::*;

/// Horizontal alignment relative to an anchor `x` coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

impl Canvas {
    /// Width of `s` in logical pixels.
    pub fn text_width(&mut self, f: Font, s: &str) -> f32 {
        self.text.extent(f, self.scale, s).0 as f32 / self.scale
    }

    /// Draw a Unicode-shaped line using a shared font renderer. Size and position are logical pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn shaped_text(
        &mut self,
        renderer: &mut typography::TextRenderer,
        font: typography::FontId,
        size: f32,
        axes: &[([u8; 4], f32)],
        x: f32,
        y: f32,
        color: Color,
        text: &str,
    ) -> std::io::Result<f32> {
        let scale = self.scale;
        let run = renderer.line(font, text, size * scale, axes)?;
        let (xi, yi) = ((x * scale).round() as i32, (y * scale).round() as i32);
        let pad = (size * scale).ceil() as i32;
        for i in 0..self.clip_count() {
            let clip = self.clip_at(i);
            if clip.0 >= clip.2 || clip.1 >= clip.3 {
                continue;
            }
            self.mark(
                (xi - pad).max(clip.0),
                (yi - pad).max(clip.1),
                (xi + run.advance.ceil() as i32 + pad).min(clip.2),
                (yi + 3 * pad).min(clip.3),
            );
            typography::draw_line(&mut self.pixmap, clip, xi, yi, color, &run);
            if let Some(draws) = &mut self.gpu_draws {
                let logical = Rect::new(
                    clip.0 as f32 / scale,
                    clip.1 as f32 / scale,
                    (clip.2 - clip.0) as f32 / scale,
                    (clip.3 - clip.1) as f32 / scale,
                );
                let _ = draws.push_text_run(
                    (*run).clone(),
                    xi as f32 / scale,
                    yi as f32 / scale,
                    color,
                    false,
                    logical,
                );
            }
        }
        Ok(run.advance / scale)
    }

    /// Cell height (ascent + descent) of `f` in logical pixels.
    pub fn line_height(&mut self, f: Font) -> f32 {
        self.text.metrics(f, self.scale).0 as f32 / self.scale
    }

    /// Ascent (cell top to baseline) of `f` in logical pixels.
    pub fn ascent(&mut self, f: Font) -> f32 {
        self.text.metrics(f, self.scale).1 as f32 / self.scale
    }

    /// Draw `s` with its text cell's top-left at (x, y). Returns the advance width.
    pub fn text(&mut self, f: Font, x: f32, y: f32, c: Color, s: &str) -> f32 {
        let k = self.scale;
        let (xi, yi) = ((x * k).round() as i32, (y * k).round() as i32);
        let (w, h) = self.text.extent(f, k, s);
        let gpu_run = self.gpu_draws.as_ref().map(|_| self.text.gpu_run(f, k, s));
        for i in 0..self.clip_count() {
            let clip = self.clip_at(i);
            if clip.0 >= clip.2
                || clip.1 >= clip.3
                || xi > clip.2
                || yi > clip.3
                || xi + w + 8 < clip.0
                || yi + h + 4 < clip.1
            {
                continue;
            }
            // Glyphs overhang their cell (italics, descenders, ClearType fringes): mark generously.
            self.mark(
                (xi - h).max(clip.0),
                (yi - h).max(clip.1),
                (xi + w + h).min(clip.2),
                (yi + 2 * h).min(clip.3),
            );
            self.text
                .draw(&mut self.pixmap, clip, f, k, xi, yi, c, s, false);
            let clip_logical = Rect::new(
                clip.0 as f32 / k,
                clip.1 as f32 / k,
                (clip.2 - clip.0) as f32 / k,
                (clip.3 - clip.1) as f32 / k,
            );
            if let (Some(draws), Some(run)) = (&mut self.gpu_draws, &gpu_run) {
                let _ = draws.push_text_run(run.clone(), x, y, c, false, clip_logical);
            }
        }
        w as f32 / k
    }

    /// Text centered in `r` (both axes, by the cell box).
    pub fn text_center(&mut self, f: Font, r: Rect, c: Color, s: &str) {
        let w = self.text_width(f, s);
        let h = self.line_height(f);
        self.text(
            f,
            (r.cx() - w / 2.0).round(),
            (r.cy() - h / 2.0).round(),
            c,
            s,
        );
    }

    /// Distance from a text cell's top to the middle of its capitals, in logical pixels: the label's visual centre.
    /// Cuprum's win ascent puts the baseline at 0.91 em and its capitals are 0.70 em tall (the other faces are scaled to
    /// match), so the middle is the ascent less half the cap height, which is also the middle of the cell.
    pub fn cap_mid(&mut self, f: Font) -> f32 {
        self.ascent(f) - 0.35 * f32::from(f.size)
    }

    /// `text` with the middle of its capitals on `cy`: a label sits level with the icon or control it is beside when
    /// `cy` is that thing's centre. `text` takes the cell's top, so a hand-picked top (a spec's y) leaves the label a
    /// pixel or two off the icon's middle; centring the cell (as `text_center` does) or using this does not.
    pub fn text_mid(&mut self, f: Font, x: f32, cy: f32, c: Color, s: &str) -> f32 {
        let y = cy - self.cap_mid(f);
        self.text(f, x, y, c, s)
    }

    /// `f`, horizontally condensed step by step (then shrunk) until `s` fits in `max_w`.
    pub fn fit_font(&mut self, f: Font, s: &str, max_w: f32) -> Font {
        if self.text_width(f, s) <= max_w {
            return f;
        }
        let mut g = f;
        let natural = (self.text_width(f, s) / s.chars().count().max(1) as f32).round() as u16;
        let mut w = natural.max(2);
        while w > 2 {
            w -= 1;
            g = Font {
                width: w,
                natural: false,
                ..f
            };
            if self.text_width(g, s) <= max_w {
                return g;
            }
        }
        g
    }

    /// Text clipped to `max_w` (FL cuts long labels at the box edge).
    pub fn text_clip(&mut self, f: Font, x: f32, y: f32, max_w: f32, c: Color, s: &str) {
        let h = self.line_height(f);
        self.push_clip(Rect::new(x - 2.0, y - 4.0, max_w + 2.0, h + 8.0));
        self.text(f, x, y, c, s);
        self.pop_clip();
    }

    /// Text vertically centred on `cy` and aligned horizontally relative to `x`. Returns the advance width.
    pub fn text_aligned(
        &mut self,
        f: Font,
        x: f32,
        cy: f32,
        align: TextAlign,
        c: Color,
        s: &str,
    ) -> f32 {
        let lh = self.line_height(f);
        let y = (cy - lh / 2.0).round();
        let x = match align {
            TextAlign::Left => x,
            TextAlign::Center => (x - self.text_width(f, s) / 2.0).round(),
            TextAlign::Right => (x - self.text_width(f, s)).round(),
        };
        self.text(f, x, y, c, s)
    }

    /// Text right-aligned to `right`.
    pub fn text_right(&mut self, f: Font, right: f32, y: f32, c: Color, s: &str) {
        let w = self.text_width(f, s);
        self.text(f, right - w, y, c, s);
    }

    /// Text rotated 90° counter-clockwise (reads bottom to top), starting at (x, y_bottom),
    /// with the glyph tops facing left at `x`. Returns the advance (upward extent).
    pub fn text_vertical(&mut self, f: Font, x: f32, y_bottom: f32, c: Color, s: &str) -> f32 {
        let k = self.scale;
        let (xi, yi) = ((x * k).round() as i32, (y_bottom * k).round() as i32);
        let (w, h) = self.text.extent(f, k, s);
        let gpu_run = self.gpu_draws.as_ref().map(|_| self.text.gpu_run(f, k, s));
        for i in 0..self.clip_count() {
            let clip = self.clip_at(i);
            if clip.0 >= clip.2
                || clip.1 >= clip.3
                || xi > clip.2
                || xi + h + 4 < clip.0
                || yi + 4 < clip.1
                || yi - w - 4 > clip.3
            {
                continue;
            }
            self.mark(
                (xi - h).max(clip.0),
                (yi - w - h).max(clip.1),
                (xi + 2 * h).min(clip.2),
                (yi + h).min(clip.3),
            );
            self.text
                .draw(&mut self.pixmap, clip, f, k, xi, yi, c, s, true);
            let clip_logical = Rect::new(
                clip.0 as f32 / k,
                clip.1 as f32 / k,
                (clip.2 - clip.0) as f32 / k,
                (clip.3 - clip.1) as f32 / k,
            );
            if let (Some(draws), Some(run)) = (&mut self.gpu_draws, &gpu_run) {
                let _ = draws.push_text_run(run.clone(), x, y_bottom, c, true, clip_logical);
            }
        }
        w as f32 / k
    }

    /// Draw a Tabler icon (24-unit grid) centred in `r`, scaled to the shorter side, in color `c`.
    pub fn icon(&mut self, icon: &tabler::TablerIcon, r: Rect, c: Color) {
        let k = r.w.min(r.h) / 24.0;
        let stroke = if icon.filled {
            None
        } else {
            Some((2.0 * k).max(1.1))
        };
        self.tabler(icon, r, c, stroke);
    }

    /// Draws the same icon rotated clockwise about the centre of its box.
    pub fn rotated_icon(&mut self, icon: &tabler::TablerIcon, r: Rect, c: Color, radians: f32) {
        if radians == 0.0 {
            return self.icon(icon, r, c);
        }
        let k = r.w.min(r.h) / 24.0;
        let stroke = if icon.filled {
            None
        } else {
            Some((2.0 * k).max(1.1))
        };
        let mut g = Glyph::new();
        g.round_caps = true;
        g.commands(icon.d, r.cx() - 12.0 * k, r.cy() - 12.0 * k, k, stroke);
        let rotation = tiny_skia::Transform::from_rotate_at(radians.to_degrees(), r.cx(), r.cy());
        for (path, _) in &mut g.shapes {
            if let Some(rotated) = path.clone().transform(rotation) {
                *path = rotated;
            }
        }
        self.glyph(c, &g);
    }

    /// An outline Tabler icon like `icon`, stroked `width` logical px wide whatever its size (small, bold glyphs).
    pub fn icon_stroke(&mut self, icon: &tabler::TablerIcon, r: Rect, c: Color, width: f32) {
        self.tabler(icon, r, c, (!icon.filled).then_some(width));
    }

    /// A Tabler icon fitted into `r`; its coverage is cached by icon, box, stroke and scale (parsing and
    /// rasterizing it again every frame was most of the cost of drawing an icon).
    fn tabler(&mut self, icon: &tabler::TablerIcon, r: Rect, c: Color, stroke: Option<f32>) {
        let mut h = Fx::default();
        h.write_u8(4);
        h.write_usize(icon.d.as_ptr() as usize);
        h.write_usize(icon.d.len());
        for v in [r.x, r.y, r.w, r.h, self.scale, stroke.unwrap_or(-1.0)] {
            h.f32(v);
        }
        let key = h.finish();
        if let Some(cov) = self.glyphs.get(key).cloned() {
            self.blend_glyph(&cov, c);
            return;
        }
        // The icon lies in the square of the shorter side centred in `r`, plus half the stroke.
        if !self.visible(r.outset(stroke.unwrap_or(0.0) + 2.0)) {
            return;
        }
        let k = r.w.min(r.h) / 24.0;
        let (ox, oy) = (r.cx() - 12.0 * k, r.cy() - 12.0 * k);
        let mut g = Glyph::new();
        g.round_caps = true;
        g.commands(icon.d, ox, oy, k, stroke);
        if let Some(cov) = self.glyph_coverage(&g) {
            self.glyphs.insert(key, cov.clone(), cov.cov.len() * 3 + 64);
            self.blend_glyph(&cov, c);
        }
    }

    /// Draw an icon glyph with subpixel (ClearType-style) coverage in color `c`.
    pub fn glyph(&mut self, c: Color, g: &Glyph) {
        let mut h = Fx::default();
        h.write_u8(3);
        h.f32(self.scale);
        for (p, erase) in &g.shapes {
            h.write_u8(u8::from(*erase));
            hash_path(&mut h, p);
        }
        let key = h.finish();
        if let Some(cov) = self.glyphs.get(key).cloned() {
            self.blend_glyph(&cov, c);
            return;
        }
        let Some(b) = g.bounds() else { return };
        if !self.visible(b.outset(2.0)) {
            return;
        }
        if let Some(cov) = self.glyph_coverage(g) {
            self.glyphs.insert(key, cov.clone(), cov.cov.len() * 3 + 64);
            self.blend_glyph(&cov, c);
        }
    }

    /// Rasterize the whole glyph (the subpixel filter needs neighbours); blending clips it.
    fn glyph_coverage(&self, g: &Glyph) -> Option<Rc<GlyphCoverage>> {
        let b = g.bounds()?;
        let k = self.scale;
        let x0 = (b.x * k).floor() as i32 - 1;
        let y0 = (b.y * k).floor() as i32;
        let x1 = (b.right() * k).ceil() as i32 + 1;
        let y1 = (b.bottom() * k).ceil() as i32;
        let (w, h) = (x1 - x0, y1 - y0);
        if w <= 0 || h <= 0 {
            return None;
        }
        let cov = glyph::coverage(g, k, x0, y0, w, h)?;
        Some(Rc::new(GlyphCoverage { x0, y0, w, h, cov }))
    }

    fn blend_glyph(&mut self, g: &GlyphCoverage, c: Color) {
        for i in 0..self.clip_count() {
            let clip = self.clip_at(i);
            self.blend_glyph_in(clip, g, c);
        }
    }

    fn blend_glyph_in(&mut self, clip: (i32, i32, i32, i32), g: &GlyphCoverage, c: Color) {
        let (x0, x1) = (g.x0.max(clip.0), (g.x0 + g.w).min(clip.2));
        let (y0, y1) = (g.y0.max(clip.1), (g.y0 + g.h).min(clip.3));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        self.mark(x0, y0, x1, y1);
        let pw = self.pixmap.width() as usize;
        let n = (x1 - x0) as usize;
        let data = self.pixmap.data_mut();
        let a = u32::from(c.a);
        let fg = [u32::from(c.r), u32::from(c.g), u32::from(c.b)];
        for y in y0..y1 {
            let src = &g.cov[((y - g.y0) * g.w + (x0 - g.x0)) as usize..][..n];
            let dst = &mut data[(y as usize * pw + x0 as usize) * 4..][..n * 4];
            for (d, cv) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src) {
                if *cv == [0, 0, 0] {
                    continue;
                }
                for ch in 0..3 {
                    let al = u32::from(cv[ch]) * a / 255;
                    d[ch] = ((fg[ch] * al + u32::from(d[ch]) * (255 - al)) / 255) as u8;
                }
            }
        }
    }
}
