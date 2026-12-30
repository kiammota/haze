// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared glyph rasterization for the CPU canvas and GPU texture atlas.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::rc::Rc;

use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;
use swash::{FontRef, Setting};
use theme::Color;
use tiny_skia::Pixmap;

use super::{FontBook, FontId, TextLayout};
use crate::cache::Lru;
use crate::text::{GpuGlyph, GpuGlyphRun};

pub struct TextRenderer {
    layout: TextLayout,
    scale: ScaleContext,
    glyphs: Lru<Rc<GpuGlyph>>,
    lines: Lru<Rc<GpuGlyphRun>>,
}

impl Default for TextRenderer {
    fn default() -> Self {
        Self {
            layout: TextLayout::default(),
            scale: ScaleContext::new(),
            glyphs: Lru::new(32 << 20),
            lines: Lru::new(8 << 20),
        }
    }
}

impl TextRenderer {
    pub fn fonts(&self) -> &FontBook {
        self.layout.book()
    }

    /// Changing the font catalog also invalidates cached text runs.
    pub fn fonts_mut(&mut self) -> &mut FontBook {
        self.lines.clear();
        self.layout.book_mut()
    }

    /// Shape and rasterize a line in device pixels, suitable for either renderer.
    pub fn line(
        &mut self,
        font: FontId,
        text: &str,
        size: f32,
        axes: &[([u8; 4], f32)],
    ) -> io::Result<Rc<GpuGlyphRun>> {
        let mut hash = DefaultHasher::new();
        font.hash(&mut hash);
        text.hash(&mut hash);
        size.to_bits().hash(&mut hash);
        for (tag, value) in axes {
            tag.hash(&mut hash);
            value.to_bits().hash(&mut hash);
        }
        let key = hash.finish();
        if let Some(line) = self.lines.get(key) {
            return Ok(Rc::clone(line));
        }
        let shaped = self.layout.shape_line(font, text, size, axes)?;
        let mut glyphs = Vec::with_capacity(shaped.glyphs.len());
        let mut bytes = 0usize;
        for g in shaped.glyphs {
            let info = self.layout.book().info(g.font).unwrap().clone();
            let mut hash = DefaultHasher::new();
            info.fingerprint.hash(&mut hash);
            info.index.hash(&mut hash);
            g.glyph.hash(&mut hash);
            size.to_bits().hash(&mut hash);
            for (tag, value) in axes {
                tag.hash(&mut hash);
                value.to_bits().hash(&mut hash);
            }
            let glyph_key = hash.finish();
            let bitmap = if let Some(bitmap) = self.glyphs.get(glyph_key) {
                Rc::clone(bitmap)
            } else {
                let data = self.layout.font_data(g.font)?;
                let font = FontRef::from_index(&data, info.index).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "font face no longer exists")
                })?;
                let variations = axes.iter().filter_map(|(tag, value)| {
                    let axis = info.axes.iter().find(|axis| axis.tag == *tag)?;
                    value.is_finite().then_some(Setting {
                        tag: u32::from_be_bytes(*tag),
                        value: value.clamp(axis.min, axis.max),
                    })
                });
                let mut scaler = self
                    .scale
                    .builder_with_id(font, [info.fingerprint, info.index as u64])
                    .size(size)
                    .hint(true)
                    .variations(variations)
                    .build();
                let image = Render::new(&[Source::Outline])
                    .format(Format::Alpha)
                    .render(&mut scaler, g.glyph);
                let mut bitmap = GpuGlyph {
                    key: glyph_key,
                    coverage: Vec::new(),
                    width: 0,
                    height: 0,
                    xmin: 0,
                    ymin: 0,
                    advance: 0.0,
                };
                if let Some(image) = image {
                    bitmap.width = image.placement.width;
                    bitmap.height = image.placement.height;
                    bitmap.xmin = image.placement.left;
                    bitmap.ymin = image.placement.top - image.placement.height as i32;
                    bitmap.coverage.reserve(image.data.len() * 4);
                    for a in image.data {
                        bitmap.coverage.extend_from_slice(&[255, 255, 255, a]);
                    }
                }
                let cost = bitmap.coverage.len() + std::mem::size_of::<GpuGlyph>();
                let bitmap = Rc::new(bitmap);
                self.glyphs.insert(glyph_key, Rc::clone(&bitmap), cost);
                bitmap
            };
            let mut glyph = (*bitmap).clone();
            glyph.xmin += g.x.round() as i32;
            glyph.ymin += g.y.round() as i32;
            glyph.advance = g.advance;
            bytes = bytes.saturating_add(glyph.coverage.len() + std::mem::size_of::<GpuGlyph>());
            glyphs.push(glyph);
        }
        let line = Rc::new(GpuGlyphRun {
            glyphs,
            advance: shaped.width,
            ascent: shaped.ascent.ceil() as i32,
        });
        if bytes <= 8 << 20 {
            self.lines.insert(key, Rc::clone(&line), bytes.max(1));
        }
        Ok(line)
    }
}

/// Composite the same glyph masks used by the GPU atlas onto the CPU canvas.
pub(crate) fn draw_line(
    pix: &mut Pixmap,
    clip: (i32, i32, i32, i32),
    x: i32,
    y: i32,
    color: Color,
    run: &GpuGlyphRun,
) {
    let width = pix.width() as i32;
    let height = pix.height() as i32;
    let data = pix.data_mut();
    let mut pen = 0.0f32;
    for g in &run.glyphs {
        let left = x + pen.round() as i32 + g.xmin;
        let top = y + run.ascent - g.ymin - g.height as i32;
        for j in 0..g.height as i32 {
            let dy = top + j;
            if dy < clip.1.max(0) || dy >= clip.3.min(height) {
                continue;
            }
            for i in 0..g.width as i32 {
                let dx = left + i;
                if dx < clip.0.max(0) || dx >= clip.2.min(width) {
                    continue;
                }
                let a = u32::from(g.coverage[((j as u32 * g.width + i as u32) * 4 + 3) as usize])
                    * u32::from(color.a)
                    / 255;
                if a == 0 {
                    continue;
                }
                let at = ((dy * width + dx) * 4) as usize;
                for (channel, value) in [color.r, color.g, color.b, 255].into_iter().enumerate() {
                    data[at + channel] =
                        ((u32::from(value) * a + u32::from(data[at + channel]) * (255 - a) + 127)
                            / 255) as u8;
                }
            }
        }
        pen += g.advance;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Canvas, DrawCommand, Rect};
    use std::path::Path;

    fn renderer() -> (TextRenderer, FontId) {
        let mut renderer = TextRenderer::default();
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fonts/Barlow/BarlowSemiCondensed-Regular.ttf");
        let font = renderer.fonts_mut().register(path).unwrap()[0];
        (renderer, font)
    }

    #[test]
    fn cpu_and_gpu_use_the_same_cached_glyphs_at_different_scales() {
        let (mut renderer, font) = renderer();
        let small = renderer.line(font, "AV café", 20.0, &[]).unwrap();
        assert!(small.glyphs.iter().any(|g| {
            g.coverage
                .iter()
                .skip(3)
                .step_by(4)
                .any(|&a| a > 0 && a < 255)
        }));
        assert!(Rc::ptr_eq(
            &small,
            &renderer.line(font, "AV café", 20.0, &[]).unwrap()
        ));
        let large = renderer.line(font, "AV café", 40.0, &[]).unwrap();
        assert!((large.advance - 2.0 * small.advance).abs() < 0.1);
        assert_ne!(small.glyphs[0].key, large.glyphs[0].key);

        let mut canvas = Canvas::new(160, 80, 2.0).unwrap();
        canvas.begin_gpu_draws();
        canvas.push_clip(Rect::new(4.0, 3.0, 30.0, 25.0));
        canvas
            .shaped_text(
                &mut renderer,
                font,
                20.0,
                &[],
                0.0,
                0.0,
                Color::rgb(0xffffff),
                "AV café",
            )
            .unwrap();
        let draws = canvas.take_gpu_draws();
        let DrawCommand::TextRun(command) = &draws.commands()[0] else {
            panic!("expected text")
        };
        assert_eq!(&command.run, &*large);
        assert!(
            canvas
                .pixmap
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] > 0)
        );
        for (i, p) in canvas.pixmap.data().as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 160, i / 160);
            if !(8..68).contains(&x) || !(6..56).contains(&y) {
                assert_eq!(p[3], 0, "pixel outside clip at {x},{y}");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn variable_axes_affect_rasterized_output() {
        let path = Path::new("C:/Windows/Fonts/SegUIVar.ttf");
        if !path.exists() {
            return;
        }
        let mut renderer = TextRenderer::default();
        let font = renderer.fonts_mut().register(path).unwrap()[0];
        assert!(
            renderer
                .fonts()
                .info(font)
                .unwrap()
                .axes
                .iter()
                .any(|a| a.tag == *b"wght")
        );
        let light = renderer
            .line(font, "Haze", 32.0, &[(*b"wght", 300.0)])
            .unwrap();
        let bold = renderer
            .line(font, "Haze", 32.0, &[(*b"wght", 800.0)])
            .unwrap();
        assert_ne!(light.glyphs[0].coverage, bold.glyphs[0].coverage);
        assert_ne!(light.glyphs[0].key, bold.glyphs[0].key);
    }
}
